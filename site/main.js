// Aesplin landing page: point the download buttons at the newest release's
// files, and play the dictation demo. Without JavaScript the buttons still go
// to the latest release page.

(function () {
  "use strict";

  // ---------- Download links ----------

  var RELEASE_API =
    "https://api.github.com/repos/atulkj/aesplin-dictation/releases/latest";

  function pickAsset(assets, kind) {
    for (var i = 0; i < assets.length; i++) {
      var name = assets[i].name || "";
      if (kind === "setup" && /x64-setup\.exe$/i.test(name)) return assets[i];
      if (kind === "portable" && /_portable\.zip$/i.test(name))
        return assets[i];
    }
    return null;
  }

  if (window.fetch) {
    fetch(RELEASE_API, { headers: { Accept: "application/vnd.github+json" } })
      .then(function (r) {
        return r.ok ? r.json() : null;
      })
      .then(function (release) {
        if (!release || !release.assets) return;
        document.querySelectorAll("[data-asset]").forEach(function (a) {
          var asset = pickAsset(release.assets, a.getAttribute("data-asset"));
          if (asset) a.href = asset.browser_download_url;
        });
        if (release.tag_name) {
          document.querySelectorAll("[data-version]").forEach(function (el) {
            el.textContent = release.tag_name;
          });
        }
      })
      .catch(function () {
        /* Keep the links to the release page. */
      });
  }

  // Close the "other downloads" menu when clicking elsewhere or pressing Esc.
  var more = document.querySelector(".dl-more");
  if (more) {
    document.addEventListener("click", function (e) {
      if (more.open && !more.contains(e.target)) more.open = false;
    });
    document.addEventListener("keydown", function (e) {
      if (e.key === "Escape" && more.open) {
        more.open = false;
        more.querySelector("summary").focus();
      }
    });
  }

  // ---------- Demo ----------

  var EXAMPLES = {
    medical: {
      title: "Progress note",
      said: "impression colon no acute findings period new paragraph plan colon number one entresto 24/26 mg twice daily period number two metoprolol 25 mg twice daily period",
      typed:
        "IMPRESSION: No acute findings.\n\nPLAN:\n1. Entresto 24/26 mg twice daily.\n2. Metoprolol 25 mg twice daily.",
      caption:
        "Medical Dictation with MedASR. Spoken commands become punctuation, headings and lists.",
    },
    inline: {
      title: "Progress note",
      mode: "medical",
      before: "Chest pain since Tuesday,",
      said: "worse on exertion and relieved by rest period",
      typed: " worse on exertion and relieved by rest.",
      caption:
        "Dictating mid-sentence: Aesplin reads the text before the cursor, so this one starts in lower case after a space.",
    },
    everyday: {
      title: "New message",
      said: "hi sam thanks for the referral I'll see her on tuesday and send you a letter after the visit",
      typed:
        "Hi Sam, thanks for the referral. I'll see her on Tuesday and send you a letter after the visit.",
      caption:
        "Everyday Dictation for letters and emails. It punctuates by itself.",
    },
  };

  var NEXT = { medical: "everyday", everyday: "inline", inline: "medical" };

  var demo = document.querySelector(".demo");
  if (!demo) return;

  var tabs = demo.querySelectorAll("[role=tab]");
  var badge = demo.querySelector(".badge");
  var said = demo.querySelector(".said");
  var saidText = demo.querySelector("[data-said]");
  var typed = demo.querySelector("[data-typed]");
  var title = demo.querySelector("[data-window-title]");
  var caption = demo.querySelector("[data-caption]");

  var reduced =
    window.matchMedia &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  var run = 0; // bumps to cancel the running loop
  var mode = "medical";

  function wait(ms, token) {
    return new Promise(function (resolve, reject) {
      setTimeout(function () {
        if (token === run) resolve();
        else reject(new Error("cancelled"));
      }, ms);
    });
  }

  function show(m) {
    var ex = EXAMPLES[m];
    mode = m;
    tabs.forEach(function (t) {
      t.setAttribute("aria-selected", String(t.dataset.mode === m));
    });
    badge.dataset.mode = ex.mode || m;
    title.textContent = ex.title;
    caption.textContent = ex.caption;
  }

  function finalFrame(m) {
    show(m);
    badge.dataset.state = "ready";
    saidText.textContent = EXAMPLES[m].said;
    said.classList.add("on");
    typed.textContent = (EXAMPLES[m].before || "") + EXAMPLES[m].typed;
  }

  function play(m) {
    var token = ++run;
    var ex = EXAMPLES[m];
    show(m);
    typed.textContent = ex.before || "";
    saidText.textContent = "";
    said.classList.remove("on");
    badge.dataset.state = "ready";

    var words = ex.said.split(" ");
    var p = wait(900, token).then(function () {
      badge.dataset.state = "listening";
      said.classList.add("on");
    });
    words.forEach(function (w, i) {
      p = p.then(function () {
        saidText.textContent += (i ? " " : "") + w;
        return wait(m === "medical" ? 190 : 230, token);
      });
    });
    return p
      .then(function () {
        badge.dataset.state = "writing";
        return wait(650, token);
      })
      .then(function () {
        // Aesplin pastes the whole dictation at once.
        typed.textContent = (ex.before || "") + ex.typed;
        badge.dataset.state = "ready";
        return wait(4200, token);
      })
      .then(function () {
        return play(NEXT[m]);
      })
      .catch(function () {
        /* A newer run took over. */
      });
  }

  tabs.forEach(function (t) {
    t.addEventListener("click", function () {
      if (reduced) finalFrame(t.dataset.mode);
      else play(t.dataset.mode);
    });
  });

  if (reduced) {
    finalFrame("medical");
    return;
  }

  // Only play while the demo is on screen.
  if ("IntersectionObserver" in window) {
    var started = false;
    new IntersectionObserver(function (entries) {
      var visible = entries[0].isIntersecting;
      if (visible && !started) {
        started = true;
        play(mode);
      } else if (!visible && started) {
        started = false;
        run++;
        finalFrame(mode);
      }
    }).observe(demo);
  } else {
    play("medical");
  }
})();
