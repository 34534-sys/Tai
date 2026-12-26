// Tai browser window. Talks only to its own origin; the token comes from this page's URL.
"use strict";
(function () {
  var token = new URLSearchParams(location.search).get("t") || "";
  var $ = function (id) { return document.getElementById(id); };
  var input, message, rows, buttons, selected = -1, busy = false, closed = false;

  function post(path, body) {
    return fetch(path, {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Tai-Token": token },
      body: JSON.stringify(body || {}),
      cache: "no-store",
      credentials: "omit",
      referrerPolicy: "no-referrer"
    }).then(function (r) {
      return r.json().catch(function () { return {}; }).then(function (data) {
        if (!r.ok) {
          var e = new Error(data.error ? String(data.error) : "HTTP " + r.status);
          e.status = r.status;
          throw e;
        }
        return data;
      });
    });
  }
  function show(text, error) {
    message.textContent = text;
    message.className = error ? "error" : "";
  }
  function setBusy(on) {
    busy = on;
    var all = document.querySelectorAll("button");
    for (var i = 0; i < all.length; i++) { all[i].disabled = on || closed; }
  }
  function fill(view) {
    if (typeof view.message === "string") { show(view.message, false); }
    if (typeof view.text === "string") { input.value = view.text; }
    if (view.chart) {
      var svg = new DOMParser().parseFromString(view.chart, "image/svg+xml").documentElement;
      $("chart").replaceChildren(document.importNode(svg, true));
    }
    if (Array.isArray(view.rows)) {
      selected = -1;
      var body = document.createDocumentFragment();
      view.rows.forEach(function (cells, index) {
        var tr = document.createElement("tr");
        cells.forEach(function (cell) {
          var td = document.createElement("td");
          td.textContent = cell;
          tr.appendChild(td);
        });
        tr.addEventListener("click", function () { select(index); });
        body.appendChild(tr);
      });
      rows.replaceChildren(body);
    }
  }
  function select(index) {
    var trs = rows.children;
    for (var i = 0; i < trs.length; i++) { trs[i].classList.toggle("selected", i === index); }
    selected = index;
  }
  function click(label) {
    if (busy || closed) { return; }
    setBusy(true);
    post("/event", { action: label, text: input.value, row: selected })
      .then(fill)
      .catch(function (e) { fail(e); })
      .then(function () { setBusy(false); });
  }
  // A rejected request (4xx) leaves the window usable; a server error (5xx) or a lost
  // connection means the Tai program has ended.
  function fail(e) {
    if (!e.status || e.status >= 500) { closed = true; }
    show("error: " + e.message, true);
  }
  function close() {
    if (closed) { return; }
    setBusy(true);
    post("/close").then(function () {
      closed = true;
      setBusy(true);
      show("Window closed. You can close this tab.", false);
    }).catch(function (e) { fail(e); setBusy(false); });
  }
  function start(view) {
    document.title = view.title;
    $("label").textContent = view.label;
    input.placeholder = view.placeholder;
    var headers = $("headers");
    view.headers.forEach(function (h) {
      var th = document.createElement("th");
      th.textContent = h;
      headers.appendChild(th);
    });
    $("table").parentNode.hidden = view.headers.length === 0;
    view.buttons.forEach(function (label) {
      var b = document.createElement("button");
      b.type = "button";
      b.textContent = label;
      b.addEventListener("click", function () { click(label); });
      buttons.appendChild(b);
    });
    fill(view);
    input.addEventListener("keydown", function (e) {
      if (e.key === "Enter" && !e.isComposing && view.buttons.length) {
        e.preventDefault();
        click(view.buttons[0]);
      }
    });
    input.focus();
  }
  document.addEventListener("DOMContentLoaded", function () {
    input = $("input");
    message = $("message");
    rows = $("rows");
    buttons = $("buttons");
    $("close").addEventListener("click", close);
    // Leaving or closing the tab asks the program to end; a reload within a few seconds
    // cancels that.
    window.addEventListener("pagehide", function () {
      if (!closed) {
        navigator.sendBeacon("/close?t=" + encodeURIComponent(token) + "&grace=1", "");
      }
    });
    setBusy(true);
    post("/event", { action: "open" })
      .then(start)
      .catch(function (e) { fail(e); })
      .then(function () { setBusy(false); });
  });
})();
