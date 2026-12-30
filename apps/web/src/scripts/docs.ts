const mobile = matchMedia('(max-width: 860px)');
const menu = document.querySelector<HTMLButtonElement>('#menu')!;
const sidebar = document.querySelector<HTMLElement>('#navigation')!;
const article = document.querySelector('main')!;
const search = document.querySelector<HTMLDialogElement>('#search')!;
const input = search.querySelector('input')!;
const list = search.querySelector('#results')!;
const options = Array.from(list.querySelectorAll('a'));
let matches = options;
let selected = 0;

function toggleMenu(open: boolean) {
  menu.setAttribute('aria-expanded', String(open));
  menu.setAttribute('aria-label', open ? 'Close menu' : 'Open menu');
  document.body.classList.toggle('menu-open', open);
  article.inert = open;
}

function arrangeMenu() {
  toggleMenu(false);
  for (const section of sidebar.querySelectorAll('details')) {
    section.open = !mobile.matches || !!section.querySelector('[aria-current]');
  }
  if (!mobile.matches) sidebar.querySelector('a[aria-current]')?.scrollIntoView({ block: 'nearest' });
}

for (const link of document.querySelectorAll<HTMLAnchorElement>('.intro ul:last-child a')) {
  const icon = sidebar.querySelector(`a[href="${link.pathname}"] svg`);
  if (icon) link.prepend(icon.cloneNode(true));
}
arrangeMenu();
mobile.addEventListener('change', arrangeMenu);
menu.onclick = () => toggleMenu(menu.getAttribute('aria-expanded') !== 'true');
window.addEventListener('pageshow', () => toggleMenu(false));

function highlight(index: number) {
  list.querySelector('[aria-selected=true]')?.setAttribute('aria-selected', 'false');
  if (!matches.length) {
    input.removeAttribute('aria-activedescendant');
    return;
  }
  selected = (index + matches.length) % matches.length;
  const result = matches[selected];
  input.setAttribute('aria-activedescendant', result.id);
  result.setAttribute('aria-selected', 'true');
  result.scrollIntoView({ block: 'nearest' });
}

function filter() {
  const query = input.value.toLowerCase().trim();
  const words = query.split(/\s+/);
  const title = (a: HTMLAnchorElement) => a.querySelector('strong')!.textContent!.toLowerCase();
  const score = (a: HTMLAnchorElement) => title(a).startsWith(query) ? 2 : Number(title(a).includes(query));
  matches = options.filter(a => {
    const text = title(a) + ' ' + a.dataset.keywords;
    a.hidden = !words.every(word => text.includes(word));
    return !a.hidden;
  }).sort((a, b) => score(b) - score(a));
  list.append(...matches);
  search.querySelector<HTMLElement>('#no-results')!.hidden = matches.length > 0;
  search.querySelector('[role=status]')!.textContent = matches.length + (matches.length === 1 ? ' result' : ' results');
  highlight(0);
}

function openSearch() {
  input.value = '';
  search.showModal();
  input.focus();
  filter();
}

for (const button of document.querySelectorAll<HTMLButtonElement>('[data-search]')) {
  button.onclick = openSearch;
}
search.querySelector<HTMLButtonElement>('[data-close]')!.onclick = () => search.close();
search.addEventListener('click', event => {
  if (event.target === search || (event.target as Element).closest('a')) search.close();
});
input.oninput = filter;
input.onkeydown = event => {
  if (event.key === 'Enter') matches[selected]?.click();
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault();
    highlight(selected + (event.key === 'ArrowDown' ? 1 : -1));
  }
};
document.addEventListener('keydown', event => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
    event.preventDefault();
    if (search.open) search.close();
    else openSearch();
  } else if (event.key === 'Escape' && !search.open && document.body.classList.contains('menu-open')) {
    toggleMenu(false);
    menu.focus();
  }
});

const notice = document.querySelector<HTMLElement>('#notice')!;
let timeout: number;
async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    notice.textContent = 'Copied';
  } catch {
    notice.textContent = 'Couldn’t copy. Select the text and copy it manually.';
  }
  clearTimeout(timeout);
  timeout = window.setTimeout(() => { notice.textContent = ''; }, 2500);
}
const markdown = document.querySelector<HTMLButtonElement>('[data-copy]')!;
markdown.onclick = () => copy(markdown.dataset.copy!);

const template = document.querySelector<HTMLTemplateElement>('#copy-button')!;
for (const pre of document.querySelectorAll('article pre')) {
  const code = pre.querySelector('code')!;
  const button = template.content.firstElementChild!.cloneNode(true) as HTMLButtonElement;
  button.onclick = () => copy(code.textContent!.trimEnd());
  const block = document.createElement('div');
  block.className = 'example';
  pre.before(block);
  block.append(pre, button);
  if (code.classList.contains('language-sh')) block.dataset.label = 'Terminal';
}

const clients = Array.from(document.querySelectorAll<HTMLElement>('.connect h3'));
if (clients.length) {
  const picker = document.createElement('div');
  picker.className = 'clients';
  picker.setAttribute('role', 'group');
  picker.setAttribute('aria-label', 'Client');
  document.querySelector('#choose-a-client')!.after(picker);
  const panels = clients.map(heading => {
    const panel = document.createElement('section');
    heading.before(panel);
    panel.append(heading);
    while (panel.nextElementSibling && !panel.nextElementSibling.matches('h2,h3')) {
      panel.append(panel.nextElementSibling);
    }
    const button = document.createElement('button');
    button.textContent = heading.textContent;
    button.onclick = () => select(panel);
    picker.append(button);
    return { panel, button };
  });
  function select(active: HTMLElement) {
    for (const { panel, button } of panels) {
      panel.hidden = panel !== active;
      button.setAttribute('aria-pressed', String(panel === active));
    }
  }
  function showClient() {
    const active = clients.findIndex(h => '#' + h.id === location.hash);
    if (active >= 0) select(panels[active].panel);
  }
  select(panels[0].panel);
  showClient();
  window.addEventListener('hashchange', showClient);
}

const outline = Array.from(document.querySelectorAll<HTMLAnchorElement>('.outline a'));
function markSection() {
  const atBottom = window.innerHeight + scrollY >= document.documentElement.scrollHeight - 2;
  const active = outline.filter(link => document.getElementById(link.hash.slice(1))!.getBoundingClientRect().top <= 130).pop();
  const target = outline.find(link => link.hash === location.hash);
  const current = atBottom ? target ?? (scrollY ? outline.at(-1) : outline[0]) : active ?? outline[0];
  for (const link of outline) {
    if (link === current) link.setAttribute('aria-current', 'location');
    else link.removeAttribute('aria-current');
  }
}
markSection();
window.addEventListener('scroll', markSection, { passive: true });
window.addEventListener('hashchange', markSection);
