// The crypto wallet: accounts (keys stay sealed in the vault, never shown), the chain and its JSON-RPC endpoint,
// connected sites, and the approval dialog every signature or transaction from a Cascade Browser page waits for.

(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;
const short = a => a ? a.slice(0, 6) + "…" + a.slice(-4) : "";
let showing = null;

async function manager() {
  let s;
  try { s = await call("wallet_summary"); } catch (e) { fail(e); return; }
  const accounts = s.accounts.map(([name, address]) => `<div class="row"><div><b>${esc(name || "Account")}</b><div class="muted mono">${esc(address)}</div></div><button class="btn sm" data-remove="${esc(address)}">Remove</button></div>`).join("") || `<div class="empty-list">No accounts yet. Make one or import a private key.</div>`;
  const sites = Object.entries(s.connections).map(([origin, list]) => `<div class="row"><div><b>${esc(origin)}</b><div class="muted mono">${list.map(esc).join(", ")}</div></div><button class="btn sm" data-disconnect="${esc(origin)}">Disconnect</button></div>`).join("") || `<div class="empty-list">No site is connected.</div>`;
  openModal(`<section class="settings" role="dialog" aria-label="Wallet" style="width:640px"><div class="settings-main"><div class="settings-head"><h2>Wallet</h2><button class="icon-btn" data-close title="Close">${ic("x")}</button></div><div class="settings-body">
    <p class="muted">Keys are sealed in Cascade's vault. Sites and the assistant only ever see the addresses you share; every signature and transaction asks you first.</p>
    <h3>Accounts</h3>${accounts}
    <div class="flex" style="gap:8px;margin:10px 0"><input class="input" id="walletName" placeholder="Name" maxlength="64" style="flex:1"><button class="btn sm primary" id="walletCreate">New account</button></div>
    <div class="flex" style="gap:8px;margin-bottom:14px"><input class="input" id="walletKey" type="password" placeholder="Private key (hex) to import" style="flex:1"><button class="btn sm" id="walletImport">Import</button></div>
    <h3>Network</h3>
    <div class="flex" style="gap:8px;margin-bottom:6px"><input class="input" id="walletChain" value="${esc(String(parseInt(s.chain, 16)))}" placeholder="Chain id" style="width:110px"><input class="input" id="walletRpc" value="${esc(s.rpc[s.chain] || "")}" placeholder="JSON-RPC endpoint (https://…)" style="flex:1"><button class="btn sm" id="walletSave">Save</button></div>
    <h3>Connected sites</h3>${sites}
  </div></div></section>`);
  const val = id => document.getElementById(id).value.trim();
  const again = p => p.then(manager).catch(fail);
  document.getElementById("walletCreate").onclick = () => again(call("wallet_create", { name: val("walletName") || "Account" }));
  document.getElementById("walletImport").onclick = () => { const key = val("walletKey"); if (key) again(call("wallet_import", { name: val("walletName") || "Imported", key })); };
  document.getElementById("walletSave").onclick = () => again(call("wallet_set_chain", { chain: val("walletChain"), rpc: val("walletRpc") || null }));
  document.querySelectorAll("[data-remove]").forEach(b => b.onclick = () => { if (confirm("Remove this account? Its key is deleted from Cascade; keep a backup if it holds funds.")) again(call("wallet_remove", { address: b.dataset.remove })); });
  document.querySelectorAll("[data-disconnect]").forEach(b => b.onclick = () => again(call("wallet_disconnect", { origin: b.dataset.disconnect })));
}

async function review() {
  let list;
  try { list = await call("wallet_pending"); } catch (e) { return; }
  const next = list[0];
  if (!next || (showing && showing === next.id)) return;
  showing = next.id;
  const connect = next.method === "eth_requestAccounts";
  let picker = "";
  if (connect) {
    const s = await call("wallet_summary").catch(() => ({ accounts: [] }));
    picker = s.accounts.length ? `<select class="input" id="walletPick" style="width:100%;margin-top:8px">${s.accounts.map(([n, a]) => `<option value="${esc(a)}">${esc(n)} · ${esc(short(a))}</option>`).join("")}</select>` : `<p class="muted">Make an account in /wallet first.</p>`;
  }
  openModal(`<div class="dialog" style="width:540px"><div class="big">${ic("shield")}</div><h3>${esc(next.origin)}</h3><p>${esc(next.summary)}</p>${connect ? "" : `<details><summary>Details</summary><pre class="mono" style="white-space:pre-wrap;max-height:220px;overflow:auto">${esc(next.params)}</pre></details>`}${picker}<div class="flex mt" style="justify-content:center"><button class="btn" id="walletDeny">Refuse</button><button class="btn primary" id="walletAllow">${ic("check")}${connect ? "Connect" : "Approve"}</button></div></div>`);
  const decide = approve => {
    const pick = document.getElementById("walletPick");
    call("wallet_decide", { id: next.id, approve, account: approve && pick ? pick.value : null }).catch(fail).finally(() => { showing = null; closeModal(); setTimeout(review, 200); });
  };
  document.getElementById("walletAllow").onclick = () => decide(true);
  document.getElementById("walletDeny").onclick = () => decide(false);
}

window.__TAURI__.event.listen("cascade://wallet", () => review()).then(u => B.listeners.push(u));

COMMANDS.splice(COMMANDS.length - 1, 0, ["/wallet", "Crypto wallet: accounts, network, connected sites"]);
const baseRun = window.runCommand;
window.runCommand = function (c) {
  if (c === "/wallet") { input.value = ""; $("#commandMenu").hidden = true; autoGrow(); manager(); return; }
  baseRun(c);
};
const baseSend = window.send;
window.send = function () {
  if (/^\/wallet$/i.test(input.value.trim())) { input.value = ""; autoGrow(); manager(); return; }
  baseSend();
};
})();
