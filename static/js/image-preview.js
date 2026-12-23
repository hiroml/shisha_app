(function () {
  function showPreview(input) {
    const preview = document.getElementById(input.dataset.preview);
    if (!preview) return;
    const file = input.files && input.files[0];
    if (!file) {
      preview.style.display = "none";
      preview.src = "";
      return;
    }
    const reader = new FileReader();
    reader.onload = (e) => {
      preview.src = e.target.result;
      preview.style.display = "block";
    };
    reader.readAsDataURL(file);
  }

  document.addEventListener("DOMContentLoaded", () => {
    document.querySelectorAll("input[type=file][data-preview]").forEach((input) => {
      input.addEventListener("change", () => showPreview(input));
    });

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
        if (files && files.length > 0) {
          input.files = files;
          input.dispatchEvent(new Event("change"));
        }
      });
      zone.addEventListener("click", (e) => {
        if (e.target !== input) input.click();
      });
    });
  });
})();
