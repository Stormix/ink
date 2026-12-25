type Browser = Navigator & {
  userAgentData?: { platform: string; mobile: boolean };
};

function desktopPlatform({ userAgentData, platform, userAgent, maxTouchPoints }: Browser) {
  const os = userAgentData?.platform || platform || userAgent;
  if (userAgentData?.mobile || /Android|iPhone|iPad|iPod|Windows Phone/i.test(userAgent)) return;
  if (/^Win|Windows NT/i.test(os)) return 'windows';
  // iPadOS can identify itself as a Mac when requesting desktop sites.
  if (/Mac/i.test(os) && maxTouchPoints <= 1) return 'mac';
}

const downloads = document.querySelector<HTMLDialogElement>('#downloads')!;
const desktop = desktopPlatform(navigator);
const trigger = document.querySelector<HTMLAnchorElement>('[data-download]')!;

if (desktop) {
  const preferred = document.querySelector<HTMLElement>(`.platform[data-platform="${desktop}"]`)!;
  preferred.classList.add('preferred');
  preferred.querySelector('h3')!.append(' · Suggested');
  if (desktop === 'mac') {
    for (const mac of document.querySelectorAll('a[data-platform="mac"]')) {
      const windows = mac.previousElementSibling!;
      mac.classList.replace('g', 'b');
      windows.classList.replace('b', 'g');
      windows.before(mac);
    }
  }
}

if (typeof downloads.showModal === 'function') {
  trigger.setAttribute('aria-haspopup', 'dialog');
  trigger.addEventListener('click', event => {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    downloads.showModal();
  });
}
