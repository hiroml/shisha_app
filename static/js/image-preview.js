(function () {
  // サーバーが直接読める形式。それ以外(AVIFなど)はブラウザでJPEGに変換してから送る。
  const SUPPORTED = ["image/jpeg", "image/png", "image/webp"];
  const MAX_SIZE = 1600;

  async function toJpeg(file) {
    const bitmap = await createImageBitmap(file);
    const scale = Math.min(1, MAX_SIZE / Math.max(bitmap.width, bitmap.height));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    const context = canvas.getContext("2d");
    // JPEGは透明を持てないので、黒くならないよう白を敷く。
    context.fillStyle = "#fff";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    const blob = await new Promise((resolve) => canvas.toBlob(resolve, "image/jpeg", 0.9));
    if (!blob) throw new Error("conversion failed");
    return new File([blob], file.name.replace(/\.[^.]*$/, "") + ".jpg", { type: "image/jpeg" });
  }

  function setFile(input, file) {
    const transfer = new DataTransfer();
    if (file) transfer.items.add(file);
    input.files = transfer.files;
  }

  function showPreview(input) {
    const preview = document.getElementById(input.dataset.preview);
    if (!preview) return;
    if (preview.src.startsWith("blob:")) URL.revokeObjectURL(preview.src);
    const file = input.files[0];
    preview.style.display = file ? "block" : "none";
    if (file) preview.src = URL.createObjectURL(file);
    else preview.removeAttribute("src");
  }

  async function handleChange(input) {
    const file = input.files[0];
    if (file && !SUPPORTED.includes(file.type)) {
      const submit = input.form && input.form.querySelector("button[type=submit]");
      if (submit) submit.disabled = true;
      try {
        const converted = await toJpeg(file);
        // 変換中に別の画像が選ばれていたら、そちらを優先する。
        if (input.files[0] === file) setFile(input, converted);
      } catch (e) {
        if (input.files[0] === file) {
          setFile(input, null);
          alert("この画像は読み込めませんでした。別の形式の画像を選んでください。");
        }
      } finally {
        if (submit) submit.disabled = false;
      }
    }
    showPreview(input);
  }

  function choose(input, file) {
    setFile(input, file);
    input.dispatchEvent(new Event("change"));
  }

  // Ctrl+Vを使えないスマホ向けのボタン。対応していないブラウザには出さない。
  function addPasteButton(input) {
    if (!navigator.clipboard || !navigator.clipboard.read) return;
    const button = document.createElement("button");
    button.type = "button";
    button.className = "button button--secondary button--small paste-button";
    button.textContent = "コピーした画像を貼り付け";
    button.addEventListener("click", async () => {
      try {
        for (const item of await navigator.clipboard.read()) {
          const type = item.types.find((t) => t.startsWith("image/"));
          if (!type) continue;
          choose(input, new File([await item.getType(type)], "clipboard", { type }));
          return;
        }
        alert("コピーした画像がありません。");
      } catch (e) {
        alert("クリップボードを読み取れませんでした。ブラウザの許可を確認してください。");
      }
    });
    (input.closest("label") || input).after(button);
  }

  document.addEventListener("DOMContentLoaded", () => {
    const inputs = Array.from(document.querySelectorAll("input[type=file][data-preview]"));
    inputs.forEach((input) => {
      input.addEventListener("change", () => handleChange(input));
      addPasteButton(input);
    });

    if (inputs.length > 0) {
      document.addEventListener("paste", (event) => {
        const data = event.clipboardData;
        const file = data && Array.from(data.files).find((f) => f.type.startsWith("image/"));
        if (!file) return;
        // 表計算などは文字と画像を同時にコピーする。入力欄への文字の貼り付けは邪魔しない。
        const typing = event.target.closest && event.target.closest("input, textarea");
        if (typing && data.getData("text/plain")) return;
        event.preventDefault();
        choose(inputs[0], file);
      });
    }

    document.querySelectorAll("[data-dropzone]").forEach((zone) => {
      const input = document.getElementById(zone.dataset.dropzone);
      if (!input) return;
      ["dragenter", "dragover"].forEach((evt) => {
        zone.addEventListener(evt, (e) => {
          e.preventDefault();
          zone.classList.add("dropzone--active");
        });
      });
      ["dragleave", "drop"].forEach((evt) => {
        zone.addEventListener(evt, (e) => {
          e.preventDefault();
          zone.classList.remove("dropzone--active");
        });
      });
      zone.addEventListener("drop", (e) => {
        const files = e.dataTransfer && e.dataTransfer.files;
        if (files && files.length > 0) choose(input, files[0]);
      });
      zone.addEventListener("click", (e) => {
        if (e.target !== input) input.click();
      });
    });
  });
})();
