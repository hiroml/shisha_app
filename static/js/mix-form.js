(function () {
  const form = document.querySelector("[data-mix-form]");
  if (!form) return;
  const rows = form.querySelector("[data-mix-rows]");
  const bar = form.querySelector("[data-mix-bar]");
  const total = form.querySelector("[data-mix-total]");
  const cost = form.querySelector("[data-mix-cost]");
  const empty = form.querySelector("[data-mix-empty]");
  const even = form.querySelector("[data-mix-even]");
  const search = form.querySelector("[data-mix-search]");
  const count = form.querySelector("[data-mix-count]");
  const template = document.getElementById("mix-row-template");
  const options = Array.from(form.querySelectorAll(".mix-option"));
  const allRows = () => Array.from(rows.children);
  const num = (input) => Math.max(0, parseFloat(input.value) || 0);
  const round1 = (v) => Math.round(v * 10) / 10;

  // 8色まで。9種類目以降はサーバー側と同じく共通のグレー(0)にする。
  const setColor = (el, index) => {
    el.className = el.className.replace(/\s*mix-color-\d/g, "");
    el.classList.add("mix-color-" + (index < 8 ? index + 1 : 0));
  };

  // 計算の決まりはサーバー側(src/pricing.rs)と同じ。使用量(g)がなければ、1回15gとして割合から出す。
  function costText(list, ratios, grams) {
    const estimated = !grams.some((v) => v > 0);
    const sum = ratios.reduce((a, b) => a + b, 0);
    let yen = 0;
    let missing = 0;
    list.forEach((row, i) => {
      const unit = parseFloat(options.find((o) => o.dataset.id === row.dataset.id).dataset.unit) || 0;
      const amount = estimated ? (sum > 0 ? (ratios[i] / sum) * 15 : 0) : grams[i];
      if (unit > 0 && amount > 0) yen += unit * amount;
      else missing += 1;
    });
    if (!(yen > 0)) return "";
    return "原価 約" + Math.round(yen).toLocaleString("ja-JP") + "円" +
      (estimated ? "（15gで作った場合の目安）" : "") +
      (missing > 0 ? "　量か値段がない" + missing + "種類は含みません" : "");
  }

  function refresh() {
    const list = allRows();
    const ratios = list.map((r) => num(r.querySelector("[data-ratio]")));
    const grams = list.map((r) => num(r.querySelector("[data-grams]")));
    const useRatio = ratios.some((v) => v > 0);
    const values = useRatio ? ratios : grams;
    const sum = values.reduce((a, b) => a + b, 0);
    const base = useRatio ? Math.max(100, sum) : sum;

    bar.replaceChildren();
    list.forEach((row, i) => {
      setColor(row.querySelector(".swatch"), i);
      if (!(values[i] > 0)) return;
      const segment = document.createElement("span");
      segment.className = "mix-segment";
      setColor(segment, i);
      const percent = (values[i] / base) * 100;
      segment.style.width = percent + "%";
      segment.title = row.querySelector(".mix-row-name").firstChild.textContent + " " + Math.round(percent) + "%";
      bar.append(segment);
    });

    const over = useRatio && sum > 100.05;
    total.classList.toggle("error", over);
    if (useRatio) {
      total.textContent = "合計 " + round1(sum) + "%" + (over ? "（100%を超えています）" : sum < 99.95 ? "（残り " + round1(100 - sum) + "%）" : "");
    } else {
      total.textContent = sum > 0 ? "合計 " + round1(sum) + "g" : "";
    }
    cost.textContent = costText(list, ratios, grams);
    empty.hidden = list.length > 0;
    even.hidden = list.length < 2;

    const chosen = new Set(list.map((r) => r.dataset.id));
    options.forEach((o) => o.setAttribute("aria-pressed", String(chosen.has(o.dataset.id))));
  }

  function add(option) {
    const { id, name, brand } = option.dataset;
    const row = template.content.firstElementChild.cloneNode(true);
    row.dataset.id = id;
    const label = row.querySelector(".mix-row-name");
    label.append(name);
    const meta = document.createElement("span");
    meta.className = "card-meta";
    meta.textContent = brand;
    label.append(meta);
    row.querySelector("[name=flavor_ids]").value = id;
    const ratio = row.querySelector("[data-ratio]");
    ratio.name = "ratio_" + id;
    ratio.setAttribute("aria-label", name + "の割合");
    const gram = row.querySelector("[data-grams]");
    gram.name = "grams_" + id;
    gram.setAttribute("aria-label", name + "の使用量");
    row.querySelector("[data-remove]").setAttribute("aria-label", name + "を外す");
    rows.append(row);
  }

  options.forEach((option) => {
    option.addEventListener("click", () => {
      const row = allRows().find((r) => r.dataset.id === option.dataset.id);
      if (row) row.remove();
      else add(option);
      refresh();
    });
  });
  rows.addEventListener("click", (event) => {
    if (!event.target.closest("[data-remove]")) return;
    event.target.closest(".mix-row").remove();
    refresh();
  });
  rows.addEventListener("input", refresh);
  even.addEventListener("click", () => {
    const list = allRows();
    const each = Math.floor(1000 / list.length) / 10;
    list.forEach((row, i) => {
      // 端数は最後の1つに寄せて、合計をちょうど100%にする。
      const value = i === list.length - 1 ? round1(100 - each * (list.length - 1)) : each;
      row.querySelector("[data-ratio]").value = value;
    });
    refresh();
  });

  search.addEventListener("input", () => {
    const q = search.value.trim().toLowerCase();
    let found = 0;
    form.querySelectorAll(".mix-brand").forEach((group) => {
      const brandHit = group.dataset.mixBrand.toLowerCase().includes(q);
      let hits = 0;
      group.querySelectorAll(".mix-option").forEach((o) => {
        const hit = brandHit || o.dataset.name.toLowerCase().includes(q);
        o.hidden = !hit;
        if (hit) hits += 1;
      });
      found += hits;
      group.hidden = hits === 0;
      if (q) group.open = hits > 0;
    });
    count.textContent = q ? "該当するフレーバー: " + found + "件" : "";
  });
  // 絞り込み欄や数値欄でEnterを押したときに、入力途中のまま送信されるのを防ぐ。
  form.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && event.target.matches("input:not([name=name])")) event.preventDefault();
  });

  refresh();
})();
