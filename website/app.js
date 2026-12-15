// Open-LaTeX Product Website — lightweight vanilla JS (zero dependencies)

(function () {
  const RELEASE_VERSION = "v0.5.0";
  const RELEASE_BASE = `https://github.com/VesperAkshay/open-latex/releases/download/${RELEASE_VERSION}`;
  const THEME_KEY = "open_latex_theme";

  // 1. Theme Toggle (Obsidian Dark default <-> Vellum Warm Paper Light)
  const root = document.documentElement;
  function applyTheme(theme) {
    if (theme === "light") {
      root.setAttribute("data-theme", "light");
    } else {
      root.removeAttribute("data-theme");
    }
    const toggle = document.getElementById("themeToggle");
    if (toggle) {
      const isLight = theme === "light";
      toggle.setAttribute("aria-label", isLight ? "Switch to dark theme" : "Switch to light theme");
      toggle.setAttribute("title", isLight ? "Switch to Obsidian dark" : "Switch to Vellum light");
      toggle.setAttribute("aria-pressed", String(isLight));
    }
  }

  const savedTheme = localStorage.getItem(THEME_KEY);
  applyTheme(savedTheme === "light" ? "light" : "dark");

  const themeToggle = document.getElementById("themeToggle");
  if (themeToggle) {
    themeToggle.addEventListener("click", () => {
      const next = root.getAttribute("data-theme") === "light" ? "dark" : "light";
      localStorage.setItem(THEME_KEY, next);
      applyTheme(next);
    });
  }

  // 2. Subtle Loading Screen (shows once per session, quick ~0.6s fade, respects reduced motion)
  const loader = document.getElementById("loader");
  if (loader) {
    const alreadySeen = sessionStorage.getItem("open_latex_loaded") === "1";
    const reduced = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (alreadySeen || reduced) {
      loader.classList.add("is-done");
    } else {
      const finish = () => {
        loader.classList.add("is-done");
        sessionStorage.setItem("open_latex_loaded", "1");
      };
      window.addEventListener("load", () => setTimeout(finish, 520));
      setTimeout(finish, 1100);
    }
  }

  // 3. Mobile Nav Drawer
  const nav = document.getElementById("siteNav");
  const navToggle = document.getElementById("navToggle");
  if (nav && navToggle) {
    navToggle.addEventListener("click", () => {
      const open = nav.classList.toggle("is-open");
      navToggle.setAttribute("aria-expanded", String(open));
    });
    nav.querySelectorAll(".nav-links a").forEach((link) => {
      link.addEventListener("click", () => {
        nav.classList.remove("is-open");
        navToggle.setAttribute("aria-expanded", "false");
      });
    });
  }

  // 4. Toast helper
  let toastTimer = null;
  function showToast(msg) {
    let el = document.getElementById("toast");
    if (!el) {
      el = document.createElement("div");
      el.id = "toast";
      el.className = "toast";
      el.setAttribute("role", "status");
      el.setAttribute("aria-live", "polite");
      document.body.appendChild(el);
    }
    el.textContent = msg;
    el.classList.add("show");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove("show"), 2000);
  }

  // 5. Copy buttons
  document.querySelectorAll("[data-copy]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const text = btn.getAttribute("data-copy") || "";
      const original = btn.textContent;
      try {
        await navigator.clipboard.writeText(text);
        showToast("Copied to clipboard");
      } catch {
        const ta = document.createElement("textarea");
        ta.value = text;
        ta.style.position = "fixed";
        ta.style.opacity = "0";
        document.body.appendChild(ta);
        ta.select();
        document.execCommand("copy");
        document.body.removeChild(ta);
        showToast("Copied to clipboard");
      }
      if (btn.classList.contains("copy-btn")) {
        btn.textContent = "Copied";
        setTimeout(() => {
          btn.textContent = original;
        }, 1600);
      }
    });
  });

  // 6. OS Auto-Detection for Hero Download Button & Quick Install Command
  const osBtn = document.getElementById("osDownloadBtn");
  const quickCmdText = document.getElementById("quickCmdText");
  const quickCmdCopy = document.getElementById("quickCmdCopy");
  if (osBtn) {
    const ua = navigator.userAgent.toLowerCase();
    let label = `Download ${RELEASE_VERSION}`;
    let href = "downloads.html";
    let cmd = "curl -fsSL https://raw.githubusercontent.com/VesperAkshay/open-latex/main/install.sh | sh";

    if (ua.includes("win")) {
      label = `Download for Windows`;
      href = `${RELEASE_BASE}/open-latex-gui-x86_64-pc-windows-msvc.exe`;
      cmd = "irm https://raw.githubusercontent.com/VesperAkshay/open-latex/main/install.ps1 | iex";
    } else if (ua.includes("mac")) {
      label = `Download for macOS`;
      href = `${RELEASE_BASE}/open-latex-gui-aarch64-apple-darwin.tar.gz`;
    } else if (ua.includes("linux")) {
      label = `Download for Linux`;
      href = `${RELEASE_BASE}/open-latex-gui-x86_64-unknown-linux-gnu.tar.gz`;
    }

    osBtn.textContent = label;
    osBtn.setAttribute("href", href);
    if (quickCmdText && quickCmdCopy) {
      quickCmdText.textContent = cmd;
      quickCmdCopy.setAttribute("data-copy", cmd);
    }
  }

  // 7. Accessible OS Install Tabs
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

  // 8. Subtle Scroll Reveal
  const reveals = document.querySelectorAll(".reveal");
  const reducedMotion = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (!reducedMotion && "IntersectionObserver" in window && reveals.length > 0) {
    const observer = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (entry.isIntersecting) {
            entry.target.classList.add("is-visible");
            observer.unobserve(entry.target);
          }
        });
      },
      { threshold: 0.08 }
    );
    reveals.forEach((el) => observer.observe(el));
  } else {
    reveals.forEach((el) => el.classList.add("is-visible"));
  }
})();
