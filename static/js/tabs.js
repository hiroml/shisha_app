document.addEventListener('DOMContentLoaded', () => {
  document.querySelectorAll('.tabs[data-slide]').forEach((nav) => {
    const track = document.querySelector(nav.dataset.slide);
    if (!track) return;
    const links = Array.from(nav.querySelectorAll('a'));
    links.forEach((link, index) => {
      link.addEventListener('click', (event) => {
        event.preventDefault();
        track.dataset.active = String(index);
        links.forEach((l, i) => l.classList.toggle('active', i === index));
        window.history.replaceState(null, '', link.href);
      });
    });
  });
});
