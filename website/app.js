// Open-LaTeX Product Website — lightweight vanilla JS (zero dependencies)

(function () {
  const RELEASE_VERSION = "v0.3.1";
  const RELEASE_BASE = `https://github.com/VesperAkshay/open-latex/releases/download/${RELEASE_VERSION}`;

  // 1. Branded Loading Screen (shows once per browser session, respects reduced motion)
  const loader = document.getElementById("loader");
  if (loader) {
    const alreadySeen = sessionStorage.getItem("open_latex_loaded") === "1";
    const reduced = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (alreadySeen || reduced) {
      loader.classList.add("is-done");
    } else {
      window.addEventListener("load", () => {
        setTimeout(() => {
          loader.classList.add("is-done");
          sessionStorage.setItem("open_latex_loaded", "1");
        }, 720);
      });
      // Safety timeout so loader never gets stuck
      setTimeout(() => loader.classList.add("is-done"), 1800);
    }
  }

  // 2. Mobile Nav Drawer
  const nav = document.getElementById("siteNav");
  const navToggle = document.getElementById("navToggle");
  if (nav && navToggle) {
    navToggle.addEventListener("click", () => {
      const open = nav.classList.toggle("is-open");
      navToggle.setAttribute("aria-expanded", String(open));
    });
  }

  // 3. Toast helper
  let toastTimer = null;
  function showToast(msg) {
    let el = document.getElementById("toast");
    if (!el) {
      el = document.createElement("div");
      el.id = "toast";
      el.className = "toast";
      document.body.appendChild(el);
    }
    el.textContent = msg;
    el.classList.add("show");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove("show"), 2000);
  }

  // 4. Copy buttons
  document.querySelectorAll("[data-copy]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const text = btn.getAttribute("data-copy") || "";
      try {
        await navigator.clipboard.writeText(text);
        showToast("Copied to clipboard!");
      } catch {
        const ta = document.createElement("textarea");
        ta.value = text;
        document.body.appendChild(ta);
        ta.select();
        document.execCommand("copy");
        document.body.removeChild(ta);
        showToast("Copied!");
      }
    });
  });

  // 5. OS Auto-Detection for Hero Download Button & Quick Install Command
  const osBtn = document.getElementById("osDownloadBtn");
  const quickCmdText = document.getElementById("quickCmdText");
  const quickCmdCopy = document.getElementById("quickCmdCopy");
  if (osBtn) {
    const ua = navigator.userAgent.toLowerCase();
    let label = `Download ${RELEASE_VERSION}`;
    let href = "downloads.html";
    let cmd = "curl -fsSL https://raw.githubusercontent.com/VesperAkshay/open-latex/main/install.sh | sh";

    if (ua.includes("win")) {
      label = `Download for Windows (${RELEASE_VERSION})`;
      href = `${RELEASE_BASE}/open-latex-gui-x86_64-pc-windows-msvc.exe`;
      cmd = "irm https://raw.githubusercontent.com/VesperAkshay/open-latex/main/install.ps1 | iex";
    } else if (ua.includes("mac")) {
      label = `Download for macOS (${RELEASE_VERSION})`;
      href = `${RELEASE_BASE}/open-latex-gui-aarch64-apple-darwin.tar.gz`;
    } else if (ua.includes("linux")) {
      label = `Download for Linux (${RELEASE_VERSION})`;
      href = `${RELEASE_BASE}/open-latex-gui-x86_64-unknown-linux-gnu.tar.gz`;
    }

    osBtn.textContent = label;
    osBtn.setAttribute("href", href);
    if (quickCmdText && quickCmdCopy) {
      quickCmdText.textContent = cmd;
      quickCmdCopy.setAttribute("data-copy", cmd);
    }
  }

  // 6. Accessible OS Install Tabs
  document.querySelectorAll("[data-tab-group]").forEach((group) => {
    const buttons = group.querySelectorAll("[data-tab]");
    const panels = group.querySelectorAll("[data-panel]");
    buttons.forEach((btn) => {
      btn.addEventListener("click", () => {
        const target = btn.getAttribute("data-tab");
        buttons.forEach((b) => {
          const active = b === btn;
          b.classList.toggle("active", active);
          b.setAttribute("aria-selected", String(active));
        });
        panels.forEach((p) => {
          p.classList.toggle("active", p.getAttribute("data-panel") === target);
        });
      });
    });
  });

  // 7. Scroll reveal
  const reveals = document.querySelectorAll(".reveal");
  if ("IntersectionObserver" in window && reveals.length > 0) {
    const observer = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (entry.isIntersecting) {
            entry.target.classList.add("is-visible");
            observer.unobserve(entry.target);
          }
        });
      },
      { threshold: 0.1 }
    );
    reveals.forEach((el) => observer.observe(el));
  } else {
    reveals.forEach((el) => el.classList.add("is-visible"));
  }
})();
