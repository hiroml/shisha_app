(function () {
  document.addEventListener("DOMContentLoaded", () => {
    document.querySelectorAll("input[type=file][data-preview]").forEach((input) => {
      const preview = document.getElementById(input.dataset.preview);
      if (!preview) return;
      input.addEventListener("change", () => {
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
      });
    });
  });
})();
