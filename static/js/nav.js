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
