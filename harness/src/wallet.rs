//! The crypto wallet behind the built-in browser's `window.ethereum`: Ethereum accounts whose private keys stay
//! sealed in the vault, per-site connections, and a queue of requests (sign a message, sign typed data, send a
//! transaction) that wait for the user to approve or refuse each one. Agents and pages never see a key; they see
//! addresses, and only for sites the user connected.

use anyhow::{Context, Result, bail, ensure};
use extras::zeroize::Zeroizing;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

const PURPOSE: &str = "wallet";
const FILE: &str = "wallet";
const MAX_STORE: u64 = 4 << 20;
const MAX_ACCOUNTS: usize = 64;
/// How long a page waits for the user before the request is refused.
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Account {
    name: String,
    address: String,
    /// The private key, hex; only ever inside the sealed store and while signing.
    key: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Store {
    accounts: Vec<Account>,
    /// Origin → addresses the user shared with it.
    connections: BTreeMap<String, Vec<String>>,
    /// The chain pages see, as 0x-hex, and the JSON-RPC endpoint per chain for sending.
    chain: String,
    rpc: BTreeMap<String, String>,
}

/// What the app shows about the wallet: never a key.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub accounts: Vec<(String, String)>,
    pub connections: BTreeMap<String, Vec<String>>,
    pub chain: String,
    pub rpc: BTreeMap<String, String>,
}

fn path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("wallet").join(FILE)
}

fn load(workspace: &Path) -> Result<Store> {
    let p = path(workspace);
    if !p.exists() {
        return Ok(Store { chain: "0x1".into(), ..Default::default() });
    }
    let key = crate::vault::master_key(workspace)?;
    let bytes = crate::vault::open(&key, PURPOSE, FILE, &crate::vault::read_bounded(&p, MAX_STORE)?)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn save(workspace: &Path, store: &Store) -> Result<()> {
    let p = path(workspace);
    std::fs::create_dir_all(p.parent().context("wallet folder")?)?;
    let key = crate::vault::master_key(workspace)?;
    let plain = Zeroizing::new(serde_json::to_vec(store)?);
    crate::config::write_atomic(&p, &crate::vault::seal(&key, PURPOSE, FILE, &plain)?)
}

pub fn keccak(data: &[u8]) -> [u8; 32] {
    extras::keccak::keccak256(data)
}

/// A secp256k1 private key, wiped when dropped.
pub struct SigningKey(Zeroizing<[u8; 32]>);

impl SigningKey {
    fn from_slice(bytes: &[u8]) -> Option<Self> {
        let secret: [u8; 32] = bytes.try_into().ok()?;
        extras::secp256k1::valid(&secret).then(|| Self(Zeroizing::new(secret)))
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Result<Vec<u8>> {
    let t = text.trim().trim_start_matches("0x");
    ensure!(t.len().is_multiple_of(2), "hex text has an odd length");
    (0..t.len()).step_by(2).map(|i| u8::from_str_radix(&t[i..i + 2], 16).context("not hex")).collect()
}

/// The EIP-55 checksummed address of a key.
pub fn address_of(key: &SigningKey) -> String {
    let point = extras::secp256k1::public_key(&key.0).expect("a checked key");
    let hash = keccak(&point[1..]);
    checksum(&hex(&hash[12..]))
}

fn checksum(lower: &str) -> String {
    let lower = lower.trim_start_matches("0x").to_ascii_lowercase();
    let hash = keccak(lower.as_bytes());
    let mut out = String::from("0x");
    for (i, c) in lower.chars().enumerate() {
        let nibble = (hash[i / 2] >> if i % 2 == 0 { 4 } else { 0 }) & 0x0f;
        out.push(if c.is_ascii_alphabetic() && nibble >= 8 { c.to_ascii_uppercase() } else { c });
    }
    out
}

fn signing_key(hex_key: &str) -> Result<SigningKey> {
    let bytes = Zeroizing::new(unhex(hex_key)?);
    ensure!(bytes.len() == 32, "a private key is 32 bytes");
    SigningKey::from_slice(&bytes).context("this is not a valid private key")
}

/// r ‖ s ‖ v over a 32-byte hash, v = 27 + recovery id (what personal_sign and typed-data signatures carry).
fn sign_hash(key: &SigningKey, hash: &[u8; 32]) -> (Vec<u8>, u8) {
    let (signature, recovery) = extras::secp256k1::sign_prehash_recoverable(&key.0, hash).expect("a checked key");
    (signature.to_vec(), recovery)
}

fn rsv(key: &SigningKey, hash: &[u8; 32]) -> String {
    let (mut rs, v) = sign_hash(key, hash);
    rs.push(27 + v);
    format!("0x{}", hex(&rs))
}

/// EIP-191 personal message hash.
pub fn personal_hash(message: &[u8]) -> [u8; 32] {
    let mut data = format!("\x19Ethereum Signed Message:\n{}", message.len()).into_bytes();
    data.extend_from_slice(message);
    keccak(&data)
}

/// ---- EIP-712 typed data ----
fn type_dependencies(primary: &str, types: &serde_json::Map<String, Value>, found: &mut Vec<String>) {
    let base = primary.split('[').next().unwrap_or(primary);
    if found.iter().any(|f| f == base) || !types.contains_key(base) {
        return;
    }
    found.push(base.to_string());
    if let Some(fields) = types[base].as_array() {
        for f in fields {
            if let Some(t) = f["type"].as_str() {
                type_dependencies(t, types, found);
            }
        }
    }
}

fn encode_type(primary: &str, types: &serde_json::Map<String, Value>) -> String {
    let mut deps = Vec::new();
    type_dependencies(primary, types, &mut deps);
    deps.retain(|d| d != primary);
    deps.sort();
    let mut out = String::new();
    for name in std::iter::once(primary.to_string()).chain(deps) {
        let fields: Vec<String> = types[&name]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| format!("{} {}", f["type"].as_str().unwrap_or(""), f["name"].as_str().unwrap_or("")))
            .collect();
        out.push_str(&format!("{name}({})", fields.join(",")));
    }
    out
}

fn uint_word(value: &Value) -> Result<[u8; 32]> {
    let mut word = [0u8; 32];
    match value {
        Value::Number(n) => {
            let v = n.as_u64().context("numbers above 2^64 must be given as strings")?;
            word[24..].copy_from_slice(&v.to_be_bytes());
        }
        Value::String(s) if s.starts_with("0x") => {
            // JSON-RPC quantities drop leading zeros ("0x1"), so an odd number of digits is normal here.
            let digits = &s[2..];
            let bytes = if digits.len() % 2 == 1 { unhex(&format!("0{digits}"))? } else { unhex(digits)? };
            ensure!(bytes.len() <= 32, "number too large");
            word[32 - bytes.len()..].copy_from_slice(&bytes);
        }
        Value::String(s) => {
            // Decimal digits, possibly beyond 64 bits.
            for ch in s.trim().chars() {
                let d = ch.to_digit(10).context("not a decimal number")? as u16;
                let mut carry = d;
                for b in word.iter_mut().rev() {
                    let v = *b as u16 * 10 + carry;
                    *b = v as u8;
                    carry = v >> 8;
                }
                ensure!(carry == 0, "number too large");
            }
        }
        Value::Bool(b) => word[31] = *b as u8,
        _ => bail!("cannot read {value} as a number"),
    }
    Ok(word)
}

fn encode_value(kind: &str, value: &Value, types: &serde_json::Map<String, Value>) -> Result<[u8; 32]> {
    if let Some(inner) = kind.strip_suffix("[]").or_else(|| kind.rfind('[').map(|i| &kind[..i])) {
        let items = value.as_array().context("an array field holds no array")?;
        let mut data = Vec::new();
        for item in items {
            data.extend_from_slice(&encode_value(inner, item, types)?);
        }
        return Ok(keccak(&data));
    }
    if types.contains_key(kind) {
        return struct_hash(kind, value, types);
    }
    Ok(match kind {
        "string" => keccak(value.as_str().context("a string field holds no string")?.as_bytes()),
        "bytes" => keccak(&unhex(value.as_str().context("a bytes field holds no hex")?)?),
        "address" => {
            let bytes = unhex(value.as_str().context("an address field holds no address")?)?;
            ensure!(bytes.len() == 20, "an address is 20 bytes");
            let mut w = [0u8; 32];
            w[12..].copy_from_slice(&bytes);
            w
        }
        "bool" => {
            let mut w = [0u8; 32];
            w[31] = value.as_bool().unwrap_or(false) as u8;
            w
        }
        k if k.starts_with("bytes") => {
            let bytes = unhex(value.as_str().context("a fixed bytes field holds no hex")?)?;
            ensure!(bytes.len() <= 32, "fixed bytes are at most 32");
            let mut w = [0u8; 32];
            w[..bytes.len()].copy_from_slice(&bytes);
            w
        }
        k if k.starts_with("uint") => uint_word(value)?,
        k if k.starts_with("int") => {
            // Two's complement for negative decimal or number values.
            match value {
                Value::Number(n) if n.as_i64().is_some_and(|v| v < 0) => {
                    let v = n.as_i64().unwrap_or(0);
                    let mut w = [0xffu8; 32];
                    w[24..].copy_from_slice(&v.to_be_bytes());
                    w
                }
                _ => uint_word(value)?,
            }
        }
        other => bail!("typed data uses an unknown type {other}"),
    })
}

fn struct_hash(kind: &str, value: &Value, types: &serde_json::Map<String, Value>) -> Result<[u8; 32]> {
    let mut data = keccak(encode_type(kind, types).as_bytes()).to_vec();
    for f in types[kind].as_array().into_iter().flatten() {
        let (name, t) = (f["name"].as_str().unwrap_or(""), f["type"].as_str().unwrap_or(""));
        data.extend_from_slice(&encode_value(t, &value[name], types)?);
    }
    Ok(keccak(&data))
}

/// The EIP-712 digest of eth_signTypedData_v4 data.
pub fn typed_hash(data: &Value) -> Result<[u8; 32]> {
    let types = data["types"].as_object().context("typed data has no types")?;
    let primary = data["primaryType"].as_str().context("typed data has no primaryType")?;
    let domain = struct_hash("EIP712Domain", &data["domain"], types)?;
    let mut bytes = vec![0x19, 0x01];
    bytes.extend_from_slice(&domain);
    if primary != "EIP712Domain" {
        bytes.extend_from_slice(&struct_hash(primary, &data["message"], types)?);
    }
    Ok(keccak(&bytes))
}

/// ---- transactions ----
fn rlp_bytes(bytes: &[u8]) -> Vec<u8> {
    if bytes.len() == 1 && bytes[0] < 0x80 {
        return bytes.to_vec();
    }
    let mut out = rlp_length(bytes.len(), 0x80);
    out.extend_from_slice(bytes);
    out
}

fn rlp_length(len: usize, offset: u8) -> Vec<u8> {
    if len < 56 {
        return vec![offset + len as u8];
    }
    let be: Vec<u8> = len.to_be_bytes().iter().copied().skip_while(|b| *b == 0).collect();
    let mut out = vec![offset + 55 + be.len() as u8];
    out.extend(be);
    out
}

fn rlp_list(items: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = items.concat();
    let mut out = rlp_length(body.len(), 0xc0);
    out.extend(body);
    out
}

/// A quantity as minimal big-endian bytes (0 is empty).
fn quantity(value: &str) -> Result<Vec<u8>> {
    let word = uint_word(&Value::String(value.to_string()))?;
    Ok(word.iter().copied().skip_while(|b| *b == 0).collect())
}

#[allow(clippy::too_many_arguments)]
/// Signs an EIP-1559 transaction; returns the raw transaction (0x02 ‖ rlp) as hex.
pub fn sign_eip1559(
    key: &SigningKey,
    chain: &str,
    nonce: &str,
    max_priority: &str,
    max_fee: &str,
    gas: &str,
    to: Option<&str>,
    value: &str,
    data: &[u8],
) -> Result<String> {
    let to_bytes = match to {
        Some(t) => unhex(t)?,
        None => Vec::new(),
    };
    let fields = vec![
        rlp_bytes(&quantity(chain)?),
        rlp_bytes(&quantity(nonce)?),
        rlp_bytes(&quantity(max_priority)?),
        rlp_bytes(&quantity(max_fee)?),
        rlp_bytes(&quantity(gas)?),
        rlp_bytes(&to_bytes),
        rlp_bytes(&quantity(value)?),
        rlp_bytes(data),
        rlp_list(&[]),
    ];
    let mut payload = vec![0x02];
    payload.extend(rlp_list(&fields));
    let (rs, v) = sign_hash(key, &keccak(&payload));
    let mut signed = fields;
    signed.push(rlp_bytes(&[v][..if v == 0 { 0 } else { 1 }]));
    signed.push(rlp_bytes(&rs[..32].iter().copied().skip_while(|b| *b == 0).collect::<Vec<_>>()));
    signed.push(rlp_bytes(&rs[32..].iter().copied().skip_while(|b| *b == 0).collect::<Vec<_>>()));
    let mut raw = vec![0x02];
    raw.extend(rlp_list(&signed));
    Ok(format!("0x{}", hex(&raw)))
}

/// ---- accounts and sites ----
pub fn summary(workspace: &Path) -> Result<Summary> {
    let s = load(workspace)?;
    Ok(Summary {
        accounts: s.accounts.iter().map(|a| (a.name.clone(), a.address.clone())).collect(),
        connections: s.connections,
        chain: s.chain,
        rpc: s.rpc,
    })
}

/// Makes a new account with a fresh random key; returns its address.
pub fn create(workspace: &Path, name: &str) -> Result<String> {
    let bytes = Zeroizing::new(crate::vault::random_bytes::<32>()?);
    let key = SigningKey::from_slice(&bytes[..]).context("could not make a key")?;
    add(workspace, name, &key, &hex(&bytes[..]))
}

/// Imports a private key (hex); returns its address.
pub fn import(workspace: &Path, name: &str, private_key: &str) -> Result<String> {
    let key = signing_key(private_key)?;
    add(workspace, name, &key, private_key.trim().trim_start_matches("0x"))
}

fn add(workspace: &Path, name: &str, key: &SigningKey, hex_key: &str) -> Result<String> {
    let mut s = load(workspace)?;
    ensure!(s.accounts.len() < MAX_ACCOUNTS, "Cascade keeps at most {MAX_ACCOUNTS} wallet accounts");
    let address = address_of(key);
    ensure!(!s.accounts.iter().any(|a| a.address == address), "this account is already in the wallet");
    s.accounts.push(Account {
        name: name.chars().take(64).collect(),
        address: address.clone(),
        key: hex_key.to_string(),
    });
    save(workspace, &s)?;
    Ok(address)
}

pub fn remove(workspace: &Path, address: &str) -> Result<()> {
    let mut s = load(workspace)?;
    s.accounts.retain(|a| !a.address.eq_ignore_ascii_case(address));
    s.connections.values_mut().for_each(|list| list.retain(|a| !a.eq_ignore_ascii_case(address)));
    save(workspace, &s)
}

pub fn set_chain(workspace: &Path, chain: &str, rpc: Option<&str>) -> Result<()> {
    let mut s = load(workspace)?;
    let id = format!(
        "0x{:x}",
        u64::from_str_radix(chain.trim_start_matches("0x"), if chain.starts_with("0x") { 16 } else { 10 })
            .context("not a chain id")?
    );
    if let Some(url) = rpc {
        ensure!(
            url.starts_with("https://") || url.starts_with("http://127.0.0.1") || url.starts_with("http://localhost"),
            "the JSON-RPC endpoint must be HTTPS (or this computer)"
        );
        s.rpc.insert(id.clone(), url.to_string());
    }
    s.chain = id;
    save(workspace, &s)
}

pub fn disconnect(workspace: &Path, origin: &str) -> Result<()> {
    let mut s = load(workspace)?;
    s.connections.remove(origin);
    save(workspace, &s)
}

/// Addresses shared with `origin`.
pub fn accounts_for(workspace: &Path, origin: &str) -> Vec<String> {
    load(workspace).ok().and_then(|s| s.connections.get(origin).cloned()).unwrap_or_default()
}

pub fn chain(workspace: &Path) -> String {
    load(workspace).map(|s| s.chain).unwrap_or_else(|_| "0x1".into())
}

/// ---- approvals ----
/// A request waiting for the user.
#[derive(Debug, Clone, Serialize)]
pub struct Pending {
    pub id: u64,
    pub origin: String,
    pub method: String,
    pub params: String,
    /// A plain description for the approval dialog.
    pub summary: String,
}

#[derive(Default)]
struct Queue {
    next: u64,
    pending: Vec<Pending>,
    /// id → approved, with the account the user picked for connection requests.
    decided: BTreeMap<u64, (bool, Option<String>)>,
}

static QUEUE: Mutex<Option<Queue>> = Mutex::new(None);
static SIGNAL: Condvar = Condvar::new();

pub fn pending() -> Vec<Pending> {
    QUEUE.lock().map(|q| q.as_ref().map(|q| q.pending.clone()).unwrap_or_default()).unwrap_or_default()
}

/// The user's answer to request `id`; `account` picks the address to share for a connection request.
pub fn decide(id: u64, approve: bool, account: Option<String>) -> Result<()> {
    let mut guard = QUEUE.lock().map_err(|_| anyhow::anyhow!("wallet queue poisoned"))?;
    let q = guard.get_or_insert_with(Queue::default);
    ensure!(q.pending.iter().any(|p| p.id == id), "no wallet request {id} is waiting");
    q.pending.retain(|p| p.id != id);
    q.decided.insert(id, (approve, account));
    SIGNAL.notify_all();
    Ok(())
}

fn describe(method: &str, params: &Value) -> String {
    match method {
        "eth_requestAccounts" => "wants to see your wallet address".into(),
        "personal_sign" | "eth_sign" => {
            let raw = params.get(0).and_then(Value::as_str).unwrap_or("");
            let text = unhex(raw).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_else(|| raw.to_string());
            format!("asks you to sign: {}", text.chars().take(500).collect::<String>())
        }
        m if m.starts_with("eth_signTypedData") => "asks you to sign structured data (often a permit or order)".into(),
        "eth_sendTransaction" | "eth_signTransaction" => {
            let tx = &params[0];
            format!(
                "wants to send {} wei to {} with {} bytes of data",
                tx["value"].as_str().unwrap_or("0x0"),
                tx["to"].as_str().unwrap_or("a new contract"),
                tx["data"].as_str().map_or(0, |d| d.len().saturating_sub(2) / 2)
            )
        }
        "wallet_switchEthereumChain" => {
            format!("wants to switch to chain {}", params[0]["chainId"].as_str().unwrap_or("?"))
        }
        other => format!("asks for {other}"),
    }
}

fn wait_for(origin: &str, method: &str, params: &str) -> Result<(bool, Option<String>), String> {
    let parsed: Value = serde_json::from_str(params).unwrap_or(Value::Null);
    let id = {
        let mut guard = QUEUE.lock().map_err(|_| "wallet queue poisoned".to_string())?;
        let q = guard.get_or_insert_with(Queue::default);
        q.next += 1;
        let id = q.next;
        q.pending.push(Pending {
            id,
            origin: origin.to_string(),
            method: method.to_string(),
            params: params.to_string(),
            summary: describe(method, &parsed),
        });
        id
    };
    let mut guard = QUEUE.lock().map_err(|_| "wallet queue poisoned".to_string())?;
    let deadline = std::time::Instant::now() + APPROVAL_TIMEOUT;
    loop {
        if let Some(answer) = guard.as_mut().and_then(|q| q.decided.remove(&id)) {
            return Ok(answer);
        }
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            if let Some(q) = guard.as_mut() {
                q.pending.retain(|p| p.id != id);
            }
            return Err("the request timed out without an answer".into());
        }
        guard = SIGNAL.wait_timeout(guard, left).map_err(|_| "wallet queue poisoned".to_string())?.0;
    }
}

fn rpc(url: &str, method: &str, params: Value) -> Result<Value> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let reply: Value = runtime.block_on(async {
        let resp = crate::network::client(crate::network::Destination::Public).post(url).json(&body).send().await?;
        anyhow::Ok(resp.json::<Value>().await?)
    })?;
    if let Some(err) = reply.get("error") {
        bail!("the node refused {method}: {}", err["message"].as_str().unwrap_or("unknown error"));
    }
    Ok(reply["result"].clone())
}

/// Handles a request a page made: asks the user, then signs (or sends) with the account's key.
pub fn handle(workspace: &Path, origin: &str, method: &str, params: &str) -> Result<String, String> {
    let fail = |e: anyhow::Error| format!("{e:#}");
    let parsed: Value = serde_json::from_str(params).unwrap_or(Value::Null);
    let store = load(workspace).map_err(fail)?;
    let shared = store.connections.get(origin).cloned().unwrap_or_default();
    match method {
        "eth_requestAccounts" => {
            if !shared.is_empty() {
                return Ok(serde_json::to_string(&shared).unwrap_or_default());
            }
            let (yes, account) = wait_for(origin, method, params)?;
            if !yes {
                return Err("the user refused to connect".into());
            }
            let address = account
                .or_else(|| store.accounts.first().map(|a| a.address.clone()))
                .ok_or("the wallet has no account yet")?;
            let mut s = load(workspace).map_err(fail)?;
            s.connections.insert(origin.to_string(), vec![address.clone()]);
            save(workspace, &s).map_err(fail)?;
            Ok(serde_json::to_string(&[address]).unwrap_or_default())
        }
        _ => {
            // Every signing call names an account; it must be one shared with this site.
            let wanted = match method {
                "personal_sign" => parsed.get(1),
                "eth_sign" | "eth_signTypedData" | "eth_signTypedData_v4" => parsed.get(0),
                "eth_sendTransaction" | "eth_signTransaction" => parsed.get(0).and_then(|t| t.get("from")),
                _ => None,
            }
            .and_then(Value::as_str)
            .map(str::to_string);
            let needs_account =
                !matches!(method, "wallet_switchEthereumChain" | "wallet_addEthereumChain" | "wallet_watchAsset");
            let account = match &wanted {
                Some(a) => store
                    .accounts
                    .iter()
                    .find(|x| x.address.eq_ignore_ascii_case(a) && shared.iter().any(|s| s.eq_ignore_ascii_case(a))),
                None => None,
            };
            if needs_account && account.is_none() {
                return Err("that account is not connected to this site".into());
            }
            let (yes, _) = wait_for(origin, method, params)?;
            if !yes {
                return Err("the user refused the request".into());
            }
            let key = match account {
                Some(a) => Some(signing_key(&a.key).map_err(fail)?),
                None => None,
            };
            match method {
                "personal_sign" | "eth_sign" => {
                    let raw = if method == "personal_sign" { parsed.get(0) } else { parsed.get(1) }
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let message =
                        if raw.starts_with("0x") { unhex(raw).map_err(fail)? } else { raw.as_bytes().to_vec() };
                    Ok(json!(rsv(key.as_ref().ok_or("no key")?, &personal_hash(&message))).to_string())
                }
                "eth_signTypedData" | "eth_signTypedData_v4" => {
                    let data: Value = match &parsed[1] {
                        Value::String(s) => serde_json::from_str(s).map_err(|e| e.to_string())?,
                        other => other.clone(),
                    };
                    Ok(json!(rsv(key.as_ref().ok_or("no key")?, &typed_hash(&data).map_err(fail)?)).to_string())
                }
                "eth_sendTransaction" | "eth_signTransaction" => {
                    let url = store
                        .rpc
                        .get(&store.chain)
                        .ok_or("set a JSON-RPC endpoint for this chain in the wallet first")?;
                    let tx = &parsed[0];
                    let from = wanted.clone().unwrap_or_default();
                    let get = |m: &str, p: Value| rpc(url, m, p).map_err(fail);
                    let nonce = get("eth_getTransactionCount", json!([from, "pending"]))?;
                    let gas = match tx["gas"].as_str() {
                        Some(g) => g.to_string(),
                        None => get("eth_estimateGas", json!([tx]))?.as_str().unwrap_or("0x5208").to_string(),
                    };
                    let tip = tx["maxPriorityFeePerGas"].as_str().map(str::to_string).unwrap_or(
                        get("eth_maxPriorityFeePerGas", json!([]))?.as_str().unwrap_or("0x3b9aca00").to_string(),
                    );
                    let block = get("eth_getBlockByNumber", json!(["latest", false]))?;
                    let base = u128::from_str_radix(
                        block["baseFeePerGas"].as_str().unwrap_or("0x0").trim_start_matches("0x"),
                        16,
                    )
                    .unwrap_or(0);
                    let tip_n = u128::from_str_radix(tip.trim_start_matches("0x"), 16).unwrap_or(0);
                    let max_fee =
                        tx["maxFeePerGas"].as_str().map(str::to_string).unwrap_or(format!("0x{:x}", base * 2 + tip_n));
                    let data = unhex(tx["data"].as_str().or(tx["input"].as_str()).unwrap_or("0x")).map_err(fail)?;
                    let raw = sign_eip1559(
                        key.as_ref().ok_or("no key")?,
                        &store.chain,
                        nonce.as_str().unwrap_or("0x0"),
                        &tip,
                        &max_fee,
                        &gas,
                        tx["to"].as_str(),
                        tx["value"].as_str().unwrap_or("0x0"),
                        &data,
                    )
                    .map_err(fail)?;
                    if method == "eth_signTransaction" {
                        return Ok(json!(raw).to_string());
                    }
                    Ok(get("eth_sendRawTransaction", json!([raw]))?.to_string())
                }
                "wallet_switchEthereumChain" => {
                    let id = parsed[0]["chainId"].as_str().ok_or("no chainId")?;
                    set_chain(workspace, id, None).map_err(fail)?;
                    Ok("null".into())
                }
                other => Err(format!("{other} is not supported yet")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "4c0883a69102937d6231471b5dbb6204fe5129617082792ae468d01a3f362318";

    #[test]
    fn address_and_personal_sign_match_web3() {
        let key = signing_key(KEY).unwrap();
        assert_eq!(address_of(&key), "0x2c7536E3605D9C16a7a3D7b1898e529396a65c23");
        // web3.eth.accounts.sign("Some data", KEY)
        assert_eq!(
            rsv(&key, &personal_hash(b"Some data")),
            "0xb91467e570a6466aa9e9876cbcd013baba02900b8979d43fe208a4a4f339f5fd6007e74cd82e037b800186422fc2da167c747ef045e5d18a5f5d4300f8e1a0291c"
        );
    }

    #[test]
    fn typed_data_matches_the_eip712_example() {
        let data = json!({
            "types": {
                "EIP712Domain": [{"name":"name","type":"string"},{"name":"version","type":"string"},{"name":"chainId","type":"uint256"},{"name":"verifyingContract","type":"address"}],
                "Person": [{"name":"name","type":"string"},{"name":"wallet","type":"address"}],
                "Mail": [{"name":"from","type":"Person"},{"name":"to","type":"Person"},{"name":"contents","type":"string"}]
            },
            "primaryType": "Mail",
            "domain": {"name":"Ether Mail","version":"1","chainId":1,"verifyingContract":"0xCcCCccccCCCCcCCCCCCcCcCccCcCCCcCcccccccC"},
            "message": {"from":{"name":"Cow","wallet":"0xCD2a3d9F938E13CD947Ec05AbC7FE734Df8DD826"},"to":{"name":"Bob","wallet":"0xbBbBBBBbbBBBbbbBbbBbbbbBBbBbbbbBbBbbBBbB"},"contents":"Hello, Bob!"}
        });
        assert_eq!(
            hex(&typed_hash(&data).unwrap()),
            "be609aee343fb3c4b28e1df9e632fca64fcfaede20f02e86244efddf30957bd2"
        );
        let cow = signing_key(&hex(&keccak(b"cow"))).unwrap();
        assert_eq!(address_of(&cow), "0xCD2a3d9F938E13CD947Ec05AbC7FE734Df8DD826");
        assert_eq!(
            rsv(&cow, &typed_hash(&data).unwrap()),
            "0x4355c47d63924e8a72e509b65029052eb6c299d53a04e167c5775fd466751c9d07299936d304c153f6443dfa05f40ff007d72911b6f72307f996231605b915621c"
        );
    }

    #[test]
    fn rlp_encodes_like_the_spec() {
        assert_eq!(rlp_bytes(b"dog"), vec![0x83, b'd', b'o', b'g']);
        assert_eq!(
            rlp_list(&[rlp_bytes(b"cat"), rlp_bytes(b"dog")]),
            vec![0xc8, 0x83, b'c', b'a', b't', 0x83, b'd', b'o', b'g']
        );
        assert_eq!(rlp_bytes(&[]), vec![0x80]);
        assert_eq!(rlp_bytes(&[0x0f]), vec![0x0f]);
        assert_eq!(quantity("0x0").unwrap(), Vec::<u8>::new());
        assert_eq!(quantity("0x1").unwrap(), vec![1]);
        assert_eq!(quantity("0x400").unwrap(), vec![4, 0]);
    }
}
