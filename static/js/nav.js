(function () {
  document.addEventListener("DOMContentLoaded", () => {
    const path = window.location.pathname;
    document.querySelectorAll(".app-nav a").forEach((link) => {
      const target = link.pathname;
      const inside = !link.hasAttribute("data-exact") && path.startsWith(target + "/");
      if (target !== "/" && (path === target || inside)) {
        link.classList.add("active");
      }
    });

    // スマホ用: 左から開くメニュー
    const toggle = document.querySelector(".nav-toggle");
    if (toggle) {
      const root = document.documentElement;
      const setOpen = (open) => {
        root.classList.toggle("nav-open", open);
        toggle.setAttribute("aria-expanded", String(open));
        toggle.setAttribute("aria-label", open ? "メニューを閉じる" : "メニューを開く");
      };
      toggle.addEventListener("click", () => setOpen(!root.classList.contains("nav-open")));
      document.querySelector(".nav-backdrop").addEventListener("click", () => setOpen(false));
      document.addEventListener("keydown", (event) => {
        if (event.key === "Escape" && root.classList.contains("nav-open")) {
          setOpen(false);
          toggle.focus();
        }
      });
      // 「戻る」で復元されたページでメニューが開いたままにならないようにする。
      window.addEventListener("pagehide", () => setOpen(false));
    }

    // 押し間違いを防ぐ確認
    document.querySelectorAll("form[data-confirm]").forEach((form) => {
      form.addEventListener("submit", (event) => {
        if (!window.confirm(form.dataset.confirm)) event.preventDefault();
      });
    });

    // 内容量のショートカットボタン
    document.querySelectorAll("[data-capacity-preset]").forEach((button) => {
      button.addEventListener("click", () => {
        button.closest("form").elements.capacity_grams.value = button.dataset.capacityPreset;
      });
    });

    // 見出しごとの開閉を、この端末に覚えておく。保存できない環境では毎回開いた状態になる。
    const sections = document.querySelectorAll(".mix-section");
    sections.forEach((section) => {
      const key = section.dataset.remember;
      if (!key) return;
      try {
        if (localStorage.getItem(key) === "closed") section.open = false;
      } catch {}
      section.addEventListener("toggle", () => {
        try {
          if (section.open) localStorage.removeItem(key);
          else localStorage.setItem(key, "closed");
        } catch {}
      });
    });
    document.querySelectorAll("[data-sections]").forEach((button) => {
      button.addEventListener("click", () => {
        sections.forEach((section) => {
          section.open = button.dataset.sections === "open";
        });
      });
    });

    // 一覧の途中でお気に入りを押しても、同じ位置に戻す。
    const scrollKey = "keep-scroll";
    try {
      const saved = JSON.parse(sessionStorage.getItem(scrollKey));
      sessionStorage.removeItem(scrollKey);
      if (saved && saved.url === window.location.href) window.scrollTo(0, saved.y);
    } catch {}
    document.querySelectorAll("form[data-keep-scroll]").forEach((form) => {
      form.addEventListener("submit", () => {
        const position = { url: window.location.href, y: window.scrollY };
        try {
          sessionStorage.setItem(scrollKey, JSON.stringify(position));
        } catch {}
      });
    });

    document.querySelectorAll(".share-row").forEach((row) => {
      const shareUrl = row.querySelector("[data-share-url]");
      shareUrl.value = window.location.origin + shareUrl.value;
      const copy = row.querySelector("[data-copy-share]");
      copy.addEventListener("click", async () => {
        shareUrl.select();
        try {
          await navigator.clipboard.writeText(shareUrl.value);
          copy.textContent = "コピーしました";
        } catch {
          copy.textContent = "選択中のURLをコピーしてください";
        }
      });
    });
  });
})();

// 右下の「一番上に戻る」ボタン。少し下までスクロールしたときだけ出す。
document.addEventListener("DOMContentLoaded", () => {
  const button = document.querySelector("[data-to-top]");
  if (!button) return;
  const update = () => button.classList.toggle("to-top--hidden", window.scrollY < 300);
  window.addEventListener("scroll", update, { passive: true });
  button.addEventListener("click", (event) => {
    event.preventDefault();
    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    window.scrollTo({ top: 0, behavior: reduced ? "auto" : "smooth" });
  });
  update();
});
