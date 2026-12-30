/* RustyDoc UI logic. Native work happens in the Rust core (via the Android bridge). */
(function () {
  "use strict";

  const A = window.Android || null;
  const $ = (sel) => document.querySelector(sel);
  const $$ = (sel) => Array.from(document.querySelectorAll(sel));

  const S = {
    doc: null,
    stack: [],
    recents: [],
    dark: false,
    night: false,
    query: "",
    matches: 0,
    pdfjs: null,
    appInfo: {},
  };

  // ---------------------------------------------------------------- helpers

  function call(name, ...args) {
    if (!A || typeof A[name] !== "function") return null;
    try {
      return A[name](...args);
    } catch (e) {
      console.warn("bridge", name, e);
      return null;
    }
  }

  function esc(s) {
    return String(s == null ? "" : s)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function fmtSize(n) {
    n = Number(n) || 0;
    if (n < 1000) return n + " B";
    const units = ["KB", "MB", "GB", "TB"];
    let v = n / 1000;
    let i = 0;
    while (v >= 1000 && i < units.length - 1) {
      v /= 1000;
      i++;
    }
    return (v >= 100 ? v.toFixed(0) : v.toFixed(1)) + " " + units[i];
  }

  function fmtTime(ts) {
    const d = new Date(Number(ts) || Date.now());
    const now = new Date();
    if (d.toDateString() === now.toDateString()) {
      return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    }
    return d.toLocaleDateString([], { month: "short", day: "numeric" });
  }

  function extOf(name) {
    const m = String(name || "").match(/\.([a-z0-9]+)$/i);
    return m ? m[1].toLowerCase() : "";
  }

  function kindLabel(kind) {
    return {
      text: "Text",
      markdown: "Markdown",
      html: "Web page",
      docx: "Word document",
      xlsx: "Spreadsheet",
      pptx: "Presentation",
      zip: "ZIP archive",
      archive: "Archive",
      epub: "EPUB book",
      image: "Image",
      pdf: "PDF",
      video: "Video",
      audio: "Audio",
      unknown: "File",
    }[kind] || "File";
  }

  function iconFor(kind, name) {
    switch (kind) {
      case "image": return "i-image";
      case "pdf": return "i-pdf";
      case "video": return "i-video";
      case "audio": return "i-music";
      case "zip": return "i-zip";
      case "archive": return "i-zip";
      case "epub": return "i-doc";
      case "docx": return "i-doc";
      case "xlsx": return "i-sheet";
      case "pptx": return "i-slides";
      case "markdown": return "i-text";
      case "text": return "i-code";
      default: break;
    }
    const e = extOf(name);
    if (/^(jpg|jpeg|png|webp|gif|bmp|heic|avif)$/.test(e)) return "i-image";
    if (e === "pdf") return "i-pdf";
    if (/^(mp4|mkv|webm|mov)$/.test(e)) return "i-video";
    if (/^(mp3|m4a|flac|wav|ogg)$/.test(e)) return "i-music";
    if (e === "zip" || e === "7z" || e === "rar" || e === "tar" || e === "tgz" || e === "gz") return "i-zip";
    if (e === "epub") return "i-doc";
    if (/^(md|markdown|txt)$/.test(e)) return "i-text";
    return "i-file";
  }

  // ---------------------------------------------------------------- theme

  function applyTheme() {
    document.documentElement.classList.toggle("dark", S.dark);
    call("setBars", S.dark);
    try { localStorage.setItem("rd_dark", S.dark ? "1" : "0"); } catch (e) {}
  }

  // ---------------------------------------------------------------- home

  function loadRecents() {
    const raw = call("getRecents");
    try {
      S.recents = JSON.parse(raw || "[]");
    } catch (e) {
      S.recents = [];
    }
    renderRecents();
  }

  function renderRecents() {
    const list = $("#recentList");
    list.innerHTML = "";
    $("#recentsEmpty").hidden = S.recents.length > 0;
    S.recents.forEach((r) => {
      const b = document.createElement("button");
      b.className = "recent-item";
      b.innerHTML =
        '<span class="recent-icon"><svg><use href="#' + iconFor(r.kind, r.name) + '"/></svg></span>' +
        '<span class="recent-meta"><span class="recent-name">' + esc(r.name) + "</span>" +
        '<span class="recent-sub">' + esc(kindLabel(r.kind)) + " · " + fmtSize(r.size) + " · " + fmtTime(r.time) + "</span></span>" +
        '<svg><use href="#i-chevron"/></svg>';
      b.addEventListener("click", () => openPath(r.path));
      list.appendChild(b);
    });
  }

  function openPath(path) {
    const raw = call("openPath", path);
    if (!raw) return;
    try {
      showDoc(JSON.parse(raw));
    } catch (e) {
      toast("Could not open this file");
    }
  }

  function showHome() {
    $("#viewer").hidden = true;
    $("#home").hidden = false;
    document.body.classList.remove("night");
    S.doc = null;
    S.stack = [];
    S.night = false;
    loadRecents();
  }

  // ---------------------------------------------------------------- viewer

  function showDoc(doc, preserveStack) {
    if (!doc) return;
    S.doc = doc;
    if (!preserveStack) S.stack = [];
    S.night = false;
    S.query = "";
    document.body.classList.remove("night");
    $("#searchBar").hidden = true;
    $("#searchInput").value = "";
    $("#searchCount").textContent = "";
    $("#searchResults").hidden = true;
    $("#searchResults").innerHTML = "";
    $("#home").hidden = true;
    $("#viewer").hidden = false;
    $("#docName").textContent = doc.displayName || doc.name || "file";
    $("#docMeta").textContent = [kindLabel(doc.kind), fmtSize(doc.size)].filter(Boolean).join(" · ");
    const canSearch = doc.kind === "text" || doc.kind === "pdf";
    $("#searchBtn").hidden = !canSearch;
    renderDoc();
    $(".doc-content").scrollTop = 0;
  }

  function renderDoc() {
    const doc = S.doc;
    const content = $("#docContent");
    if (!doc) return;

    switch (doc.kind) {
      case "text":
        content.innerHTML = renderText(doc);
        break;
      case "markdown":
        content.innerHTML = '<div class="doc-md">' + mdToHtml(doc.text || "") + "</div>";
        break;
      case "html":
        content.innerHTML =
          '<iframe class="doc-html" sandbox srcdoc="' + esc(doc.text || "") + '"></iframe>';
        break;
      case "docx":
      case "xlsx":
      case "pptx":
        content.innerHTML = '<div class="doc-office">' + (doc.html || "") + "</div>";
        break;
      case "zip":
        content.innerHTML = renderZip(doc);
        break;
      case "image":
        content.innerHTML =
          '<div class="image-wrap"><img class="doc-img" alt="" src="' + esc(doc.url || "") + '"></div>';
        break;
      case "pdf":
        content.innerHTML = '<div class="pdf-loading"><span class="spinner"></span> Rendering PDF…</div>';
        renderPdfViewer(doc);
        break;
      case "video":
        content.innerHTML =
          '<div class="media-wrap"><video controls playsinline src="' + esc(doc.url || "") + '"></video>' +
          '<div class="media-title">' + esc(doc.displayName || "") + "</div></div>";
        break;
      case "audio":
        content.innerHTML =
          '<div class="media-wrap"><div class="media-title">' + esc(doc.displayName || "") + "</div>" +
          '<audio controls src="' + esc(doc.url || "") + '"></audio></div>';
        break;
      default:
        content.innerHTML =
          '<div class="unknown"><div class="empty-icon"><svg><use href="#i-file"/></svg></div>' +
          "<h3>Can't preview this file</h3><p>" + esc(doc.displayName || "This file") +
          " is not one of the supported formats.</p></div>";
        break;
    }
    if (doc.kind === "zip") {
      content.querySelectorAll(".zip-entry[data-entry]").forEach((el) => {
        el.addEventListener("click", () => openZipEntry(el.dataset.entry));
      });
    }
  }

  function renderText(doc) {
    const html = highlight(doc.text || "", S.query);
    updateSearchCount();
    return (
      '<pre class="doc-text">' + html + "</pre>" +
      (doc.truncated
        ? '<div class="truncated-note">This file is large - only the first 8 MB are shown.</div>'
        : "")
    );
  }

  function renderZip(doc) {
    const entries = doc.entries || [];
    if (!entries.length) {
      return '<div class="unknown"><div class="empty-icon"><svg><use href="#i-zip"/></svg></div><h3>Empty archive</h3><p>This ZIP has no entries.</p></div>';
    }
    let html = '<div class="zip-list">';
    entries.forEach((e) => {
      const icon = e.dir ? "i-folder" : iconFor("", e.name);
      html +=
        '<button class="zip-entry' + (e.dir ? " dir" : "") + '"' + (e.dir ? "" : ' data-entry="' + esc(e.name) + '"') + ">" +
        '<span class="zi"><svg><use href="#' + icon + '"/></svg></span>' +
        '<span class="zip-name">' + esc(e.name) + "</span>" +
        (e.dir ? "" : '<span class="zip-size">' + fmtSize(e.size) + "</span>") +
        "</button>";
    });
    html += "</div>";
    return html;
  }

  function renderPdf(doc) {
    const pages = doc.pages || [];
    let html = '<div class="pdf-wrap">';
    pages.forEach((url, i) => {
      html +=
        '<div class="pdf-page" id="pdf-page-' + (i + 1) + '"><img loading="lazy" alt="Page ' + (i + 1) + '" src="' + esc(url) + '">' +
        '<span class="page-num">' + (i + 1) + "</span></div>";
    });
    html += "</div>";
    if (doc.pageCount && doc.truncated) {
      html += '<div class="truncated-note">Showing the first ' + pages.length + " of " + doc.pageCount + " pages.</div>";
    }
    return html;
  }

  // ---------------------------------------------------------------- pdf.js

  let pdfjsLoading = null;

  function workerBlobUrl() {
    return new Promise((resolve, reject) => {
      const xhr = new XMLHttpRequest();
      xhr.open("GET", "vendor/pdf.worker.min.js", true);
      xhr.responseType = "text";
      xhr.onload = () => {
        try {
          const blob = new Blob([xhr.responseText], { type: "application/javascript" });
          resolve(URL.createObjectURL(blob));
        } catch (e) {
          reject(e);
        }
      };
      xhr.onerror = () => reject(new Error("worker fetch failed"));
      xhr.send();
    });
  }

  function loadPdfJs() {
    if (window.pdfjsLib) return Promise.resolve(window.pdfjsLib);
    if (pdfjsLoading) return pdfjsLoading;
    pdfjsLoading = new Promise((resolve, reject) => {
      const script = document.createElement("script");
      script.src = "vendor/pdf.min.js";
      script.onload = async () => {
        if (!window.pdfjsLib) return reject(new Error("pdf.js missing"));
        try {
          window.pdfjsLib.GlobalWorkerOptions.workerSrc = await workerBlobUrl();
        } catch (e) {
          window.pdfjsLib.GlobalWorkerOptions.workerSrc = "vendor/pdf.worker.min.js";
        }
        resolve(window.pdfjsLib);
      };
      script.onerror = () => reject(new Error("pdf.js failed to load"));
      document.head.appendChild(script);
    });
    return pdfjsLoading;
  }

  async function renderPdfViewer(doc) {
    const content = $("#docContent");
    try {
      const pdfjs = await loadPdfJs();
      const pdf = await pdfjs.getDocument({ url: doc.url, isEvalSupported: false }).promise;
      const wrap = document.createElement("div");
      wrap.className = "pdf-wrap";
      content.innerHTML = "";
      content.appendChild(wrap);

      const state = { pdf: pdf, text: {}, hlNodes: [], current: -1 };
      S.pdfjs = state;
      const width = Math.max(280, content.clientWidth - 20);
      const dpr = Math.min(2, window.devicePixelRatio || 1);

      for (let n = 1; n <= pdf.numPages; n++) {
        const page = await pdf.getPage(n);
        const base = page.getViewport({ scale: 1 });
        const cssViewport = page.getViewport({ scale: width / base.width });
        const renderViewport = page.getViewport({ scale: (width / base.width) * dpr });

        const pageDiv = document.createElement("div");
        pageDiv.className = "pdf-page pdfjs-page";
        pageDiv.id = "pdf-page-" + n;
        pageDiv.style.width = Math.floor(cssViewport.width) + "px";
        pageDiv.style.height = Math.floor(cssViewport.height) + "px";

        const canvas = document.createElement("canvas");
        canvas.width = Math.floor(renderViewport.width);
        canvas.height = Math.floor(renderViewport.height);
        canvas.style.width = Math.floor(cssViewport.width) + "px";
        canvas.style.height = Math.floor(cssViewport.height) + "px";

        const textDiv = document.createElement("div");
        textDiv.className = "textLayer";
        textDiv.style.width = canvas.style.width;
        textDiv.style.height = canvas.style.height;
        textDiv.style.setProperty("--scale-factor", cssViewport.scale);

        pageDiv.appendChild(canvas);
        pageDiv.appendChild(textDiv);
        const num = document.createElement("span");
        num.className = "page-num";
        num.textContent = n;
        pageDiv.appendChild(num);
        wrap.appendChild(pageDiv);

        const ctx = canvas.getContext("2d");
        await page.render({ canvasContext: ctx, viewport: renderViewport }).promise;

        const textContent = await page.getTextContent();
        state.text[n] = textContent.items.map((it) => it.str).join(" ");
        try {
          const task = pdfjs.renderTextLayer({
            textContentSource: textContent,
            container: textDiv,
            viewport: cssViewport,
            textDivs: [],
          });
          if (task && task.promise) await task.promise;
        } catch (e) {}
      }

      $("#searchBtn").hidden = false;
      $("#docMeta").textContent = [kindLabel("pdf"), fmtSize(doc.size), pdf.numPages + (pdf.numPages === 1 ? " page" : " pages")].join(" · ");
    } catch (e) {
      S.pdfjs = null;
      const raw = call("renderPdfPages", doc.path);
      let pages = [];
      try {
        pages = JSON.parse(raw || "{}").pages || [];
      } catch (err) {}
      doc.pages = pages;
      content.innerHTML = renderPdf(doc);
      $("#searchBtn").hidden = pages.length === 0;
      toast("Full PDF engine unavailable - showing page images");
    }
  }

  function searchPdfJs() {
    const state = S.pdfjs;
    if (!state) return;
    document.querySelectorAll(".textLayer span.hl, .textLayer span.current").forEach((el) => el.classList.remove("hl", "current"));
    state.hlNodes = [];
    state.current = -1;
    const q = S.query.trim().toLowerCase();
    if (!q) {
      $("#searchCount").textContent = "";
      $("#searchPrev").hidden = true;
      $("#searchNext").hidden = true;
      return;
    }
    let total = 0;
    Object.keys(state.text).forEach((pageNum) => {
      const text = state.text[pageNum];
      const lower = text.toLowerCase();
      let idx = lower.indexOf(q);
      while (idx >= 0) {
        total++;
        idx = lower.indexOf(q, idx + q.length);
      }
    });
    document.querySelectorAll(".textLayer span").forEach((span) => {
      if (span.textContent.toLowerCase().indexOf(q) >= 0) {
        span.classList.add("hl");
        state.hlNodes.push(span);
      }
    });
    $("#searchCount").textContent = total === 0 ? "No match" : total + (total === 1 ? " match" : " matches");
    $("#searchPrev").hidden = state.hlNodes.length === 0;
    $("#searchNext").hidden = state.hlNodes.length === 0;
  }

  function navigatePdfMatch(dir) {
    const state = S.pdfjs;
    if (!state || !state.hlNodes.length) return;
    if (state.current >= 0 && state.hlNodes[state.current]) state.hlNodes[state.current].classList.remove("current");
    state.current = (state.current + dir + state.hlNodes.length) % state.hlNodes.length;
    const el = state.hlNodes[state.current];
    el.classList.add("current");
    el.scrollIntoView({ behavior: "smooth", block: "center" });
  }

  function openZipEntry(name) {
    const raw = call("extractArchive", S.doc.path, name) || call("extractZip", S.doc.path, name);
    if (!raw) return toast("Could not extract this entry");
    let doc;
    try {
      doc = JSON.parse(raw);
    } catch (e) {
      return toast("Could not read this entry");
    }
    const stack = S.stack.concat([S.doc]);
    showDoc(doc, true);
    S.stack = stack;
  }

  // ---------------------------------------------------------------- text tools

  function highlight(text, q) {
    text = String(text || "");
    if (!q) {
      S.matches = 0;
      return esc(text);
    }
    const lower = text.toLowerCase();
    const needle = q.toLowerCase();
    let out = "";
    let i = 0;
    let count = 0;
    for (;;) {
      const idx = lower.indexOf(needle, i);
      if (idx < 0) {
        out += esc(text.slice(i));
        break;
      }
      out += esc(text.slice(i, idx)) + "<mark>" + esc(text.slice(idx, idx + needle.length)) + "</mark>";
      i = idx + needle.length;
      count++;
    }
    S.matches = count;
    return out;
  }

  function updateSearchCount() {
    if (!S.query) {
      $("#searchCount").textContent = "";
      return;
    }
    $("#searchCount").textContent = S.matches === 0 ? "No match" : S.matches + (S.matches === 1 ? " match" : " matches");
  }

  function mdToHtml(src) {
    const lines = String(src || "").split(/\r?\n/);
    let html = "";
    let inCode = false;
    let code = [];
    let listType = null;
    let para = [];

    const flushPara = () => {
      if (para.length) {
        html += "<p>" + inline(para.join(" ")) + "</p>";
        para = [];
      }
    };
    const closeList = () => {
      if (listType) {
        html += "</" + listType + ">";
        listType = null;
      }
    };

    for (const line of lines) {
      if (line.trim().startsWith("```")) {
        if (inCode) {
          html += "<pre><code>" + esc(code.join("\n")) + "</code></pre>";
          code = [];
          inCode = false;
        } else {
          flushPara();
          closeList();
          inCode = true;
        }
        continue;
      }
      if (inCode) {
        code.push(line);
        continue;
      }
      const h = line.match(/^(#{1,6})\s+(.*)$/);
      if (h) {
        flushPara();
        closeList();
        html += "<h" + h[1].length + ">" + inline(h[2]) + "</h" + h[1].length + ">";
        continue;
      }
      if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
        flushPara();
        closeList();
        html += "<hr>";
        continue;
      }
      const q = line.match(/^>\s?(.*)$/);
      if (q) {
        flushPara();
        closeList();
        html += "<blockquote>" + inline(q[1]) + "</blockquote>";
        continue;
      }
      const ul = line.match(/^\s*[-*+]\s+(.*)$/);
      if (ul) {
        flushPara();
        if (listType !== "ul") {
          closeList();
          html += "<ul>";
          listType = "ul";
        }
        html += "<li>" + inline(ul[1]) + "</li>";
        continue;
      }
      const ol = line.match(/^\s*\d+[.)]\s+(.*)$/);
      if (ol) {
        flushPara();
        if (listType !== "ol") {
          closeList();
          html += "<ol>";
          listType = "ol";
        }
        html += "<li>" + inline(ol[1]) + "</li>";
        continue;
      }
      if (line.trim() === "") {
        flushPara();
        closeList();
        continue;
      }
      para.push(line);
    }
    if (inCode) html += "<pre><code>" + esc(code.join("\n")) + "</code></pre>";
    flushPara();
    closeList();
    return html;
  }

  function inline(s) {
    let t = esc(s);
    t = t.replace(/`([^`]+)`/g, "<code>$1</code>");
    t = t.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
    t = t.replace(/(^|[^*])\*([^*]+)\*/g, "$1<em>$2</em>");
    t = t.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (m, label, url) => {
      const safe = /^(https?:|mailto:)/i.test(url) ? url : "#";
      return '<a href="' + safe + '" target="_blank" rel="noopener">' + label + "</a>";
    });
    return t;
  }

  // ---------------------------------------------------------------- info

  function openInfo() {
    const d = S.doc;
    if (!d) return;
    $("#infoIcon").innerHTML = '<svg><use href="#' + iconFor(d.kind, d.displayName || "") + '"/></svg>';
    $("#infoName").textContent = d.displayName || d.name || "file";
    $("#infoKind").textContent = kindLabel(d.kind);
    const rows = [
      ["Type", kindLabel(d.kind) + (d.ext ? " (." + d.ext + ")" : "")],
      ["Size", fmtSize(d.size)],
      ["MIME", d.mime || "-"],
      ["Pages", d.pageCount ? String(d.pageCount) : null],
      ["Entries", d.entries ? String(d.entries.length) : null],
      ["Image", d.width ? d.width + " × " + d.height : null],
      ["Path", d.path || "-"],
    ].filter((r) => r[1]);
    $("#infoRows").innerHTML = rows
      .map((r) => '<div class="info-row"><span>' + esc(r[0]) + "</span><span>" + esc(r[1]) + "</span></div>")
      .join("");
    $("#infoOverlay").hidden = false;
  }

  // ---------------------------------------------------------------- search

  function openSearch() {
    if (!S.doc || (S.doc.kind !== "text" && S.doc.kind !== "pdf")) return toast("Find is not available for this file");
    $("#searchBar").hidden = false;
    $("#searchInput").focus();
  }

  function closeSearch() {
    $("#searchBar").hidden = true;
    $("#searchInput").value = "";
    $("#searchResults").hidden = true;
    $("#searchResults").innerHTML = "";
    document.querySelectorAll(".textLayer span.hl, .textLayer span.current").forEach((el) => el.classList.remove("hl", "current"));
    if (S.pdfjs) {
      S.pdfjs.hlNodes = [];
      S.pdfjs.current = -1;
    }
    $("#searchPrev").hidden = true;
    $("#searchNext").hidden = true;
    S.query = "";
    if (S.doc && S.doc.kind === "text") renderDoc();
  }

  function renderPdfSearch() {
    const box = $("#searchResults");
    const q = S.query.trim().toLowerCase();
    if (!q) {
      box.hidden = true;
      box.innerHTML = "";
      $("#searchCount").textContent = "";
      return;
    }
    let total = 0;
    const rows = [];
    (S.doc.textPages || []).forEach((p) => {
      const text = String(p.text || "").replace(/\s+/g, " ");
      const lower = text.toLowerCase();
      let idx = lower.indexOf(q);
      if (idx < 0) return;
      let count = 0;
      let snippet = "";
      while (idx >= 0) {
        count++;
        if (!snippet) {
          const start = Math.max(0, idx - 40);
          snippet = (start > 0 ? "…" : "") + text.slice(start, idx + q.length + 70).trim() + "…";
        }
        idx = lower.indexOf(q, idx + q.length);
      }
      total += count;
      rows.push(
        '<button class="search-hit" data-page="' + p.page + '">' +
        '<span class="hit-page">Page ' + p.page + " · " + count + (count === 1 ? " match" : " matches") + "</span>" +
        '<span class="hit-text">' + esc(snippet) + "</span></button>"
      );
    });
    box.innerHTML = rows.join("");
    box.hidden = rows.length === 0;
    $("#searchCount").textContent = total === 0 ? "No match" : total + (total === 1 ? " match" : " matches");
    box.querySelectorAll(".search-hit").forEach((b) => {
      b.addEventListener("click", () => {
        const target = document.getElementById("pdf-page-" + b.dataset.page);
        if (target) target.scrollIntoView({ behavior: "smooth", block: "start" });
      });
    });
  }

  // ---------------------------------------------------------------- misc

  let toastTimer = null;
  function toast(message) {
    const el = $("#toast");
    el.textContent = message;
    el.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (el.hidden = true), 2400);
  }

  function goBack() {
    if (!$("#aboutOverlay").hidden) {
      $("#aboutOverlay").hidden = true;
      return true;
    }
    if (!$("#infoOverlay").hidden) {
      $("#infoOverlay").hidden = true;
      return true;
    }
    if (!$("#searchBar").hidden) {
      closeSearch();
      return true;
    }
    if (S.stack.length) {
      const prev = S.stack.pop();
      showDoc(prev, true);
      S.stack = [];
      return true;
    }
    if (!$("#viewer").hidden) {
      showHome();
      return true;
    }
    return false;
  }

  // ---------------------------------------------------------------- entry

  window.onDocument = function (doc) {
    showDoc(doc);
  };

  window.handleBack = goBack;

  function boot() {
    try {
      const stored = localStorage.getItem("rd_dark");
      S.dark = stored === null
        ? window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches
        : stored === "1";
    } catch (e) {
      S.dark = false;
    }
    applyTheme();

    $("#themeBtn").addEventListener("click", () => {
      S.dark = !S.dark;
      applyTheme();
    });
    $("#openBtn").addEventListener("click", () => call("pickFile"));
    $("#clearRecents").addEventListener("click", () => {
      call("clearRecents");
      S.recents = [];
      renderRecents();
      toast("Recent files cleared");
    });
    $("#backBtn").addEventListener("click", goBack);
    $("#searchBtn").addEventListener("click", openSearch);
    $("#searchClose").addEventListener("click", closeSearch);
    $("#searchInput").addEventListener("input", (e) => {
      S.query = e.target.value;
      if (S.doc && S.doc.kind === "text") renderDoc();
      else if (S.pdfjs) searchPdfJs();
      else if (S.doc && S.doc.kind === "pdf") renderPdfSearch();
    });
    $("#searchPrev").addEventListener("click", () => navigatePdfMatch(-1));
    $("#searchNext").addEventListener("click", () => navigatePdfMatch(1));
    $("#nightBtn").addEventListener("click", () => {
      S.night = !S.night;
      document.body.classList.toggle("night", S.night);
    });
    $("#infoBtn").addEventListener("click", openInfo);
    $("#infoClose").addEventListener("click", () => ($("#infoOverlay").hidden = true));
    $("#shareBtn").addEventListener("click", () => {
      if (S.doc && S.doc.path) call("shareFile", S.doc.path);
    });
    $("#aboutBtn").addEventListener("click", () => {
      $("#aboutVersion").textContent = S.appInfo.version || "1.0.0";
      $("#aboutOverlay").hidden = false;
    });
    $("#aboutClose").addEventListener("click", () => ($("#aboutOverlay").hidden = true));
    $$(".about-link").forEach((a) =>
      a.addEventListener("click", () => call("openUrl", a.dataset.url))
    );

    const info = call("appInfo");
    if (info) {
      try {
        S.appInfo = JSON.parse(info);
        if (S.appInfo.version) $("#appVersion").textContent = "RustyDoc " + S.appInfo.version;
      } catch (e) {}
    }
    loadRecents();
  }

  document.addEventListener("DOMContentLoaded", boot);
})();
