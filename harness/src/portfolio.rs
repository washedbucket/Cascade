//! The portfolio: holdings, price alerts and a practice account with play money whose trades fill at live prices with a
//! fee; no real order is ever placed.

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use extras::zeroize::Zeroizing;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PURPOSE: &str = "portfolio";
const NAME: &str = "book";
const MAX_STORE: u64 = 4 << 20;
const MAX_HOLDINGS: usize = 500;
const MAX_ALERTS: usize = 200;

static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Holding {
    #[serde(default)]
    pub id: String,
    pub symbol: String,
    pub quantity: f64,
    pub cost: f64,
    #[serde(default)]
    pub note: String,
    #[serde(default = "Utc::now")]
    pub added: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Alert {
    #[serde(default)]
    pub id: String,
    pub symbol: String,
    #[serde(default)]
    pub above: Option<f64>,
    #[serde(default)]
    pub below: Option<f64>,
    #[serde(default = "Utc::now")]
    pub created: DateTime<Utc>,
    #[serde(default)]
    pub fired: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Book {
    pub holdings: Vec<Holding>,
    pub alerts: Vec<Alert>,
    #[serde(default)]
    pub paper: Vec<PaperAccount>,
}

fn path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("explore").join(NAME)
}

fn load(workspace: &Path) -> Result<Book> {
    let file = path(workspace);
    if !file.exists() {
        return Ok(Book::default());
    }
    let key = crate::vault::master_key(workspace)?;
    let bytes = crate::vault::open(&key, PURPOSE, NAME, &crate::vault::read_bounded(&file, MAX_STORE)?)?;
    serde_json::from_slice(&bytes).context("the portfolio file is unreadable")
}

fn store(workspace: &Path, book: &Book) -> Result<()> {
    let file = path(workspace);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let key = crate::vault::master_key(workspace)?;
    let plain = Zeroizing::new(serde_json::to_vec(book)?);
    crate::config::write_atomic(&file, &crate::vault::seal(&key, PURPOSE, NAME, &plain)?)
}

fn new_id() -> Result<String> {
    Ok(crate::vault::random_bytes::<8>()?.iter().map(|b| format!("{b:02x}")).collect())
}

fn symbol_ok(symbol: &str) -> Result<String> {
    let s = symbol.trim().to_uppercase();
    ensure!(
        !s.is_empty() && s.len() <= 24 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"^.=-_".contains(&b)),
        "{symbol} is not a ticker symbol"
    );
    Ok(s)
}

fn change(workspace: &Path, apply: impl FnOnce(&mut Book) -> Result<()>) -> Result<Book> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut book = load(workspace)?;
    apply(&mut book)?;
    store(workspace, &book)?;
    Ok(book)
}

pub fn book(workspace: &Path) -> Result<Book> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load(workspace)
}

pub fn save_holding(workspace: &Path, mut holding: Holding) -> Result<Book> {
    holding.symbol = symbol_ok(&holding.symbol)?;
    ensure!(
        holding.quantity.is_finite() && holding.quantity > 0.0 && holding.quantity < 1e15,
        "the amount must be a positive number"
    );
    ensure!(
        holding.cost.is_finite() && holding.cost >= 0.0 && holding.cost < 1e15,
        "the price paid must be zero or more"
    );
    holding.note = holding.note.chars().filter(|c| !c.is_control()).take(200).collect();
    change(workspace, |book| {
        if holding.id.is_empty() {
            ensure!(book.holdings.len() < MAX_HOLDINGS, "a portfolio holds up to {MAX_HOLDINGS} positions");
            holding.id = new_id()?;
            holding.added = Utc::now();
            book.holdings.push(holding);
        } else {
            let slot = book.holdings.iter_mut().find(|h| h.id == holding.id).context("that position is gone")?;
            holding.added = slot.added;
            *slot = holding;
        }
        Ok(())
    })
}

pub fn remove_holding(workspace: &Path, id: &str) -> Result<Book> {
    change(workspace, |book| {
        book.holdings.retain(|h| h.id != id);
        Ok(())
    })
}

pub fn save_alert(workspace: &Path, mut alert: Alert) -> Result<Book> {
    alert.symbol = symbol_ok(&alert.symbol)?;
    ensure!(alert.above.is_some() || alert.below.is_some(), "set a price above or below");
    for level in [alert.above, alert.below].into_iter().flatten() {
        ensure!(level.is_finite() && level > 0.0, "alert prices must be positive");
    }
    change(workspace, |book| {
        ensure!(book.alerts.len() < MAX_ALERTS, "you can keep up to {MAX_ALERTS} alerts");
        alert.id = new_id()?;
        alert.created = Utc::now();
        alert.fired = None;
        book.alerts.push(alert);
        Ok(())
    })
}

pub fn remove_alert(workspace: &Path, id: &str) -> Result<Book> {
    change(workspace, |book| {
        book.alerts.retain(|a| a.id != id);
        Ok(())
    })
}

pub fn fire(workspace: &Path, id: &str) -> Result<Book> {
    change(workspace, |book| {
        if let Some(alert) = book.alerts.iter_mut().find(|a| a.id == id) {
            alert.fired = Some(Utc::now());
        }
        Ok(())
    })
}

/// --- virtual portfolios (paper trading) -------------------------------------------------------
const MAX_PAPER: usize = 20;
const MAX_TRADES: usize = 5000;
/// What a trade costs, like a typical broker or exchange fee.
pub const PAPER_FEE: f64 = 0.001;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    pub symbol: String,
    pub quantity: f64,
    pub average: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trade {
    pub at: DateTime<Utc>,
    pub symbol: String,
    pub side: String,
    pub quantity: f64,
    pub price: f64,
    pub fee: f64,
}

/// A practice account with play money: trades fill at the live market price, with a fee, and no
/// real order is ever placed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaperAccount {
    pub id: String,
    pub name: String,
    pub start_cash: f64,
    pub cash: f64,
    #[serde(default)]
    pub positions: Vec<Position>,
    #[serde(default)]
    pub trades: Vec<Trade>,
    #[serde(default = "Utc::now")]
    pub created: DateTime<Utc>,
}

pub fn paper_create(workspace: &Path, name: &str, cash: f64) -> Result<Book> {
    ensure!(cash.is_finite() && cash > 0.0 && cash <= 1e12, "starting cash must be a positive amount");
    let name = name.trim().chars().take(60).collect::<String>();
    ensure!(!name.is_empty(), "give the practice account a name");
    let id = new_id()?;
    change(workspace, |book| {
        ensure!(book.paper.len() < MAX_PAPER, "at most {MAX_PAPER} practice accounts");
        book.paper.push(PaperAccount {
            id,
            name,
            start_cash: cash,
            cash,
            positions: Vec::new(),
            trades: Vec::new(),
            created: Utc::now(),
        });
        Ok(())
    })
}

pub fn paper_remove(workspace: &Path, id: &str) -> Result<Book> {
    change(workspace, |book| {
        book.paper.retain(|a| a.id != id);
        Ok(())
    })
}

/// Applies a fill to an account: buying needs the cash, selling needs the shares.
pub fn fill(account: &mut PaperAccount, symbol: &str, side: &str, quantity: f64, price: f64) -> Result<()> {
    let symbol = symbol_ok(symbol)?;
    ensure!(quantity.is_finite() && quantity > 0.0, "the quantity must be positive");
    ensure!(price.is_finite() && price > 0.0, "there is no price for {symbol}");
    let gross = quantity * price;
    let fee = gross * PAPER_FEE;
    match side {
        "buy" => {
            ensure!(
                account.cash + 1e-9 >= gross + fee,
                "not enough cash: the order needs {:.2} and the account has {:.2}",
                gross + fee,
                account.cash
            );
            account.cash -= gross + fee;
            match account.positions.iter_mut().find(|p| p.symbol == symbol) {
                Some(p) => {
                    p.average = (p.average * p.quantity + gross) / (p.quantity + quantity);
                    p.quantity += quantity;
                }
                None => account.positions.push(Position { symbol: symbol.clone(), quantity, average: price }),
            }
        }
        "sell" => {
            let p = account
                .positions
                .iter_mut()
                .find(|p| p.symbol == symbol)
                .with_context(|| format!("the account holds no {symbol}"))?;
            ensure!(p.quantity + 1e-9 >= quantity, "the account holds only {} {symbol}", p.quantity);
            p.quantity -= quantity;
            account.cash += gross - fee;
            account.positions.retain(|p| p.quantity > 1e-9);
        }
        other => bail_side(other)?,
    }
    account.trades.push(Trade { at: Utc::now(), symbol, side: side.to_string(), quantity, price, fee });
    if account.trades.len() > MAX_TRADES {
        account.trades.remove(0);
    }
    Ok(())
}

fn bail_side(side: &str) -> Result<()> {
    anyhow::bail!("{side} is not buy or sell")
}

/// Places a practice order at the current market price.
pub async fn paper_order(workspace: &Path, account: &str, symbol: &str, side: &str, quantity: f64) -> Result<Book> {
    let symbol = symbol_ok(symbol)?;
    let quote = crate::explore::quote(workspace, &symbol, "1d").await?;
    change(workspace, |book| {
        let target = book
            .paper
            .iter_mut()
            .find(|a| a.id == account || a.name.eq_ignore_ascii_case(account))
            .with_context(|| format!("there is no practice account {account}"))?;
        fill(target, &symbol, side, quantity, quote.price)
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct Valued {
    pub symbol: String,
    pub quantity: f64,
    pub average: f64,
    pub price: Option<f64>,
    pub value: f64,
    pub gain: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Valuation {
    pub id: String,
    pub name: String,
    pub cash: f64,
    pub positions: Vec<Valued>,
    pub total: f64,
    pub return_percent: f64,
}

/// Values a practice account at current prices (positions without a price count at cost).
pub async fn paper_value(workspace: &Path, account: &str) -> Result<Valuation> {
    let book = book(workspace)?;
    let a = book
        .paper
        .iter()
        .find(|a| a.id == account || a.name.eq_ignore_ascii_case(account))
        .with_context(|| format!("there is no practice account {account}"))?;
    let mut positions = Vec::new();
    for p in &a.positions {
        let price = crate::explore::quote(workspace, &p.symbol, "1d").await.ok().map(|q| q.price).filter(|p| *p > 0.0);
        let value = p.quantity * price.unwrap_or(p.average);
        positions.push(Valued {
            symbol: p.symbol.clone(),
            quantity: p.quantity,
            average: p.average,
            price,
            value,
            gain: value - p.quantity * p.average,
        });
    }
    let total = a.cash + positions.iter().map(|p| p.value).sum::<f64>();
    Ok(Valuation {
        id: a.id.clone(),
        name: a.name.clone(),
        cash: a.cash,
        total,
        return_percent: (total / a.start_cash - 1.0) * 100.0,
        positions,
    })
}

/// --- Binance (read-only) ----------------------------------------------------------------------
/// HMAC-SHA256, as Binance signs requests.
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    use extras::sha2::{Digest, Sha256};
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner: Vec<u8> = block.iter().map(|b| b ^ 0x36).collect();
    let outer: Vec<u8> = block.iter().map(|b| b ^ 0x5c).collect();
    let first = Sha256::new().chain_update(&inner).chain_update(message).finalize();
    Sha256::new().chain_update(&outer).chain_update(first).finalize().into()
}

#[derive(Debug, Clone, Serialize)]
pub struct ExchangeBalance {
    pub asset: String,
    pub free: f64,
    pub locked: f64,
    pub usd: Option<f64>,
}

const STABLE: [&str; 5] = ["USDT", "USDC", "FDUSD", "BUSD", "DAI"];

/// Reads the spot balances of a Binance account with a read-only API key, valued in US dollars.
pub async fn binance_balances(
    policy: &crate::network::Policy,
    base: &str,
    key: &str,
    secret: &str,
) -> Result<Vec<ExchangeBalance>> {
    let base = if base.trim().is_empty() { "https://api.binance.com" } else { base.trim().trim_end_matches('/') };
    let parsed = netwrd::compat::Url::parse(base)?;
    ensure!(
        parsed.scheme() == "https"
            && parsed.host_str().is_some_and(|h| h.ends_with("binance.com")
                || h.ends_with("binance.us")
                || h.ends_with("binance.me")
                || h.ends_with("trbinance.com")),
        "the Binance address must be an https binance.com, binance.us or trbinance.com address"
    );
    let timestamp = Utc::now().timestamp_millis();
    let query = format!("omitZeroBalances=true&recvWindow=10000&timestamp={timestamp}");
    let signature: String =
        hmac_sha256(secret.as_bytes(), query.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let url = netwrd::compat::Url::parse(&format!("{base}/api/v3/account?{query}&signature={signature}"))?;
    crate::network::check_url(policy, &url, crate::network::Destination::Public)?;
    let mut header = netwrd::compat::header::HeaderValue::from_str(key.trim())
        .context("the API key has characters a header cannot carry")?;
    header.set_sensitive(true);
    let response = crate::network::client(crate::network::Destination::Public)
        .get(url)
        .header("X-MBX-APIKEY", header)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await?;
    let account: serde_json::Value = serde_json::from_slice(
        &crate::network::read_limited(crate::network::ensure_success(response).await?, 8 << 20).await?,
    )?;
    if account.get("canTrade").and_then(serde_json::Value::as_bool) == Some(true)
        || account.get("canWithdraw").and_then(serde_json::Value::as_bool) == Some(true)
    {
        // Cascade only reads; a key that can trade or withdraw is more power than it needs.
        eprintln!("warning: this Binance key can trade or withdraw; create a read-only key for Cascade");
    }
    let prices_url = netwrd::compat::Url::parse(&format!("{base}/api/v3/ticker/price"))?;
    let prices = crate::network::request_json(
        policy,
        crate::network::Destination::Public,
        netwrd::compat::Method::GET,
        prices_url.as_str(),
        None,
        None,
    )
    .await
    .unwrap_or_default();
    let price_of = |symbol: &str| {
        prices
            .as_array()
            .and_then(|list| list.iter().find(|p| p["symbol"] == symbol))
            .and_then(|p| p["price"].as_str())
            .and_then(|p| p.parse::<f64>().ok())
    };
    let mut out = Vec::new();
    for balance in account["balances"].as_array().into_iter().flatten() {
        let asset = balance["asset"].as_str().unwrap_or_default().to_string();
        let number = |k: &str| balance[k].as_str().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        let (free, locked) = (number("free"), number("locked"));
        if free + locked <= 0.0 {
            continue;
        }
        let unit = if STABLE.contains(&asset.as_str()) {
            Some(1.0)
        } else {
            price_of(&format!("{asset}USDT")).or_else(|| price_of(&format!("{asset}USDC")))
        };
        out.push(ExchangeBalance { usd: unit.map(|p| (free + locked) * p), asset, free, locked });
    }
    out.sort_by(|a, b| b.usd.unwrap_or(0.0).total_cmp(&a.usd.unwrap_or(0.0)));
    Ok(out)
}

/// Copies exchange balances into the holdings (as `ASSET-USD` symbols), replacing earlier copies.
pub fn import_balances(workspace: &Path, source: &str, balances: &[ExchangeBalance]) -> Result<Book> {
    change(workspace, |book| {
        let tag = format!("from {source}");
        book.holdings.retain(|h| h.note != tag);
        for b in balances.iter().filter(|b| !STABLE.contains(&b.asset.as_str())) {
            let quantity = b.free + b.locked;
            let cost = b.usd.map(|u| u / quantity).unwrap_or(0.0);
            book.holdings.push(Holding {
                id: new_id()?,
                symbol: format!("{}-USD", b.asset),
                quantity,
                cost,
                note: tag.clone(),
                added: Utc::now(),
            });
        }
        ensure!(book.holdings.len() <= MAX_HOLDINGS, "at most {MAX_HOLDINGS} holdings");
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_the_rfc_4231_vector() {
        let mac = hmac_sha256(&[0x0b; 20], b"Hi There");
        let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7");
        // Binance's documented example.
        let sig: String = hmac_sha256(b"NhqPtmdSJYdKjVHjA7PZj4Mge3R5YNiP1e3UZjInClVN65XAbvqqM6A7H5fATj0j", b"symbol=LTCBTC&side=BUY&type=LIMIT&timeInForce=GTC&quantity=1&price=0.1&recvWindow=5000&timestamp=1499827319559").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(sig, "c8db56825ae71d6d79447849e617115f4a920fa2acdcab2b053c4b2838bd6b71");
    }

    #[test]
    fn paper_trades_move_cash_and_positions() {
        let mut a = PaperAccount {
            id: "1".into(),
            name: "Practice".into(),
            start_cash: 10_000.0,
            cash: 10_000.0,
            positions: Vec::new(),
            trades: Vec::new(),
            created: Utc::now(),
        };
        fill(&mut a, "aapl", "buy", 10.0, 200.0).unwrap();
        assert!((a.cash - (10_000.0 - 2000.0 - 2.0)).abs() < 1e-6);
        fill(&mut a, "AAPL", "buy", 10.0, 220.0).unwrap();
        assert!((a.positions[0].average - 210.0).abs() < 1e-9);
        assert!(fill(&mut a, "AAPL", "sell", 50.0, 230.0).is_err());
        assert!(fill(&mut a, "MSFT", "sell", 1.0, 400.0).is_err());
        assert!(fill(&mut a, "TSLA", "buy", 1000.0, 300.0).is_err(), "not enough cash");
        fill(&mut a, "AAPL", "sell", 20.0, 230.0).unwrap();
        assert!(a.positions.is_empty());
        assert_eq!(a.trades.len(), 3);
        assert!(a.cash > 10_000.0);
    }
}
