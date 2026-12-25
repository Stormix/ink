(() => {
  const system = matchMedia('(prefers-color-scheme: dark)');
  let saved: string | null = null;
  try { saved = localStorage.getItem('ink-theme'); } catch {}

  function show() {
    const dark = saved ? saved === 'dark' : system.matches;
    document.documentElement.classList.toggle('dark', dark);
    document.querySelector('[data-theme-toggle]')?.setAttribute(
      'aria-label', dark ? 'Switch to light mode' : 'Switch to dark mode',
    );
    if (document.body) {
      const color = getComputedStyle(document.documentElement).getPropertyValue('--background');
      document.querySelector<HTMLMetaElement>('meta[name="theme-color"]')!.content = color.trim();
    }
  }

  show();
  system.addEventListener('change', show);
  document.addEventListener('DOMContentLoaded', () => {
    show();
    document.querySelector('[data-theme-toggle]')?.addEventListener('click', () => {
      saved = document.documentElement.classList.contains('dark') ? 'light' : 'dark';
      try { localStorage.setItem('ink-theme', saved); } catch {}
      show();
    });
  });
})();
