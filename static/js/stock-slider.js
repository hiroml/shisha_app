document.addEventListener("DOMContentLoaded", () => {
  document.querySelectorAll("[data-stock-form]").forEach((form) => {
    const slider = form.querySelector("input[type=range]");
    const output = form.querySelector("output");
    const capacity = parseFloat(form.dataset.capacity) || 0;

    const refresh = () => {
      const percent = parseFloat(slider.value);
      const band = percent >= 50 ? "high" : percent >= 20 ? "mid" : "low";
      slider.className = "stock-slider battery--" + band;
      slider.style.setProperty("--fill", percent + "%");
      const label = (Math.round(percent * 100) / 100).toFixed(2) + "%";
      output.textContent = capacity
        ? "約" + Math.round((capacity * percent) / 100) + "g / " + capacity + "g（" + label + "）"
        : label;
      slider.setAttribute("aria-valuetext", output.textContent);
    };

    slider.addEventListener("input", refresh);
    // −/＋ は、容量が分かっていれば1g、分からなければ1%ずつ動かす。
    form.querySelectorAll("[data-stock-step]").forEach((button) => {
      button.addEventListener("click", () => {
        const direction = Number(button.dataset.stockStep);
        slider.value = capacity
          ? ((Math.round((capacity * slider.value) / 100) + direction) / capacity) * 100
          : Math.round(slider.value) + direction;
        refresh();
      });
    });
    refresh();
  });
});
