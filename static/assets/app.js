// File Host UI. Loads the whole share once from /api/tree, then navigates
// client-side using the URL hash:
//   #Home%2FPhotos      show a folder (old bookmarks keep working)
//   #search=beach       search names across the whole share
'use strict';

const ROOT = 'Home';
const IMAGE_EXT = new Set(['jpg', 'jpeg', 'png', 'gif', 'webp']);
const VIDEO_EXT = new Set(['mp4', 'webm', 'm4v', 'mov']);
const HIDDEN_EXT = new Set(['db']); // e.g. Windows Thumbs.db

const $ = (sel) => document.querySelector(sel);
const ui = {
  manager: $('.filemanager'),
  list: $('.data'),
  crumbs: $('.breadcrumbs'),
  empty: $('.nothingfound'),
  error: $('.load-error'),
  search: $('#search'),
  searchBox: $('.search'),
  back: $('#backButton'),
  viewer: $('.viewer'),
  viewerBody: $('.viewer-body'),
  viewerName: $('.viewer-name'),
  viewerOpen: $('.viewer-open'),
  prev: $('.viewer-prev'),
  next: $('.viewer-next'),
};

let tree = null;          // root folder node from /api/tree
let currentPath = ROOT;   // folder shown when not searching
let gallery = [];         // image entries in the current view
let galleryIndex = 0;
let lastFocus = null;

// ---------- helpers ----------

/** URL for a shared file: encode each path segment ("Home/a b#.jpg" -> "Home/a%20b%23.jpg"). */
const fileUrl = (path) => path.split('/').map(encodeURIComponent).join('/');
const folderHash = (path) => '#' + encodeURIComponent(path);
const extOf = (name) => (name.includes('.') ? name.split('.').pop().toLowerCase() : '');

/** Same rounding as the old UI: 1536 -> "2 KB". */
function bytesToSize(bytes) {
  const sizes = ['Bytes', 'KB', 'MB', 'GB', 'TB'];
  if (bytes === 0) return '0 Bytes';
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), sizes.length - 1);
  return Math.round(bytes / 1024 ** i) + ' ' + sizes[i];
}

function make(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** Find a folder node by its path ("Home/Photos"); null if it does not exist. */
function findFolder(path) {
  const parts = path.split('/');
  if (parts[0] !== ROOT) return null;
  let node = tree;
  for (const part of parts.slice(1)) {
    node = node.items.find((item) => item.type === 'folder' && item.name === part);
    if (!node) return null;
  }
  return node;
}

/** Every folder and file under `node` whose name contains `term` (case-insensitive). */
function searchTree(node, term, found = { folders: [], files: [] }) {
  for (const item of node.items) {
    const hit = item.name.toLowerCase().includes(term);
    if (item.type === 'folder') {
      if (hit) found.folders.push(item);
      searchTree(item, term, found);
    } else if (hit) {
      found.files.push(item);
    }
  }
  return found;
}

// ---------- rendering ----------

function folderTile(folder) {
  const link = make('a', 'folders');
  link.href = folderHash(folder.path);
  link.title = folder.path;

  // Custom logo at images/logos/<path>.png, falling back to the drawn folder icon.
  const fallback = make('span', 'icon folder' + (folder.items.length ? ' full' : ''));
  const logo = make('img', 'logo');
  logo.alt = '';
  logo.loading = 'lazy';
  logo.addEventListener('error', () => { logo.remove(); fallback.hidden = false; });
  logo.src = 'images/logos/' + fileUrl(folder.path) + '.png';
  fallback.hidden = true;

  const count = folder.items.length;
  const details = count === 0 ? 'Empty' : count === 1 ? '1 item' : count + ' items';
  link.append(logo, fallback, make('span', 'name', folder.name), make('span', 'details', details));
  const li = make('li', 'folders');
  li.append(link);
  return li;
}

function fileTile(file) {
  const ext = extOf(file.name);
  const url = fileUrl(file.path);
  const link = make('a', 'files');
  link.href = url;
  link.title = file.path;

  let icon;
  if (IMAGE_EXT.has(ext)) {
    icon = make('img', 'thumb');
    icon.alt = '';
    icon.loading = 'lazy';
    icon.src = url;
    const index = gallery.push(file) - 1;
    link.addEventListener('click', (event) => { event.preventDefault(); openViewer('image', index); });
  } else {
    icon = make('span', 'icon file' + (ext ? ' f-' + ext : ''), ext ? '.' + ext : '');
    if (ext === 'pdf') {
      link.addEventListener('click', (event) => { event.preventDefault(); openViewer('pdf', file); });
    } else if (VIDEO_EXT.has(ext)) {
      link.addEventListener('click', (event) => { event.preventDefault(); openViewer('video', file); });
    } else {
      link.target = '_blank';
      link.rel = 'noopener';
    }
  }

  link.append(icon, make('span', 'name', file.name), make('span', 'details', bytesToSize(file.size)));
  const li = make('li', 'files');
  li.append(link);
  return li;
}

function render(folders, files) {
  gallery = [];
  files = files.filter((file) => !HIDDEN_EXT.has(extOf(file.name)));
  ui.list.replaceChildren(...folders.map(folderTile), ...files.map(fileTile));
  ui.empty.hidden = folders.length + files.length > 0;

  // Restart the fade-in animation.
  ui.list.classList.remove('animated');
  void ui.list.offsetWidth;
  ui.list.classList.add('animated');
}

function renderCrumbs(path) {
  const parts = path.split('/');
  const nodes = [];
  parts.forEach((part, i) => {
    const prefix = parts.slice(0, i + 1).join('/');
    if (i < parts.length - 1) {
      const link = make('a');
      link.href = folderHash(prefix);
      link.append(make('span', 'folderName', part));
      nodes.push(link, ' ', make('span', 'arrow', '→'), ' ');
    } else {
      nodes.push(make('span', 'folderName', part));
    }
  });
  ui.crumbs.replaceChildren(...nodes);
  ui.back.href = folderHash(parts.length > 1 ? parts.slice(0, -1).join('/') : ROOT);
}

function showFolder(path) {
  currentPath = path;
  ui.manager.classList.remove('searching');
  closeSearch();
  renderCrumbs(path);
  const folder = findFolder(path);
  const items = folder ? folder.items : [];
  render(items.filter((i) => i.type === 'folder'), items.filter((i) => i.type === 'file'));
}

function showSearch(term) {
  ui.manager.classList.add('searching');
  openSearch(term);
  ui.crumbs.replaceChildren(make('span', null, 'Search results: '));
  const found = searchTree(tree, term.toLowerCase());
  render(found.folders, found.files);
}

/** Show whatever the URL hash points at. */
function route() {
  const raw = location.hash.slice(1);
  if (raw.startsWith('search=')) {
    const term = decodeURIComponent(raw.slice('search='.length)).trim();
    if (term) return showSearch(term);
    return showFolder(currentPath);
  }
  let path = ROOT;
  try { path = decodeURIComponent(raw).trim() || ROOT; } catch { /* malformed hash */ }
  showFolder(path);
}

// ---------- search box ----------

function openSearch(term) {
  ui.searchBox.classList.add('open');
  if (term !== undefined && ui.search.value.trim() !== term) ui.search.value = term;
}

function closeSearch() {
  ui.search.value = '';
  if (document.activeElement !== ui.search) ui.searchBox.classList.remove('open');
}

$('.search-toggle').addEventListener('click', () => {
  ui.searchBox.classList.add('open');
  ui.search.focus();
});

ui.search.addEventListener('input', () => {
  const term = ui.search.value.trim();
  const hash = term ? '#search=' + encodeURIComponent(term) : folderHash(currentPath);
  // Replace while typing so each keystroke is not a separate history entry.
  if (location.hash.startsWith('#search=')) history.replaceState(null, '', hash);
  else history.pushState(null, '', hash);
  route();
});

ui.search.addEventListener('keydown', (event) => {
  if (event.key === 'Escape') {
    ui.search.value = '';
    ui.search.blur();
    location.hash = folderHash(currentPath);
  }
});

ui.search.addEventListener('blur', () => {
  if (!ui.search.value.trim()) ui.searchBox.classList.remove('open');
});

// ---------- preview dialog ----------

function openViewer(kind, target) {
  let media;
  let file;
  if (kind === 'image') {
    galleryIndex = target;
    file = gallery[galleryIndex];
    media = make('img');
    media.alt = file.name;
  } else if (kind === 'pdf') {
    file = target;
    media = make('iframe');
    media.title = file.name;
  } else {
    file = target;
    media = make('video');
    media.controls = true;
    media.autoplay = true;
  }
  media.src = fileUrl(file.path);
  ui.viewerBody.replaceChildren(media);
  ui.viewer.dataset.kind = kind;
  ui.viewerName.textContent = file.name;
  ui.viewerOpen.href = fileUrl(file.path);
  const many = kind === 'image' && gallery.length > 1;
  ui.prev.hidden = !many;
  ui.next.hidden = !many;
  if (!ui.viewer.open) {
    lastFocus = document.activeElement;
    ui.viewer.showModal();
  }
}

function step(delta) {
  if (ui.viewer.dataset.kind !== 'image' || gallery.length < 2) return;
  openViewer('image', (galleryIndex + delta + gallery.length) % gallery.length);
}

ui.prev.addEventListener('click', () => step(-1));
ui.next.addEventListener('click', () => step(1));
$('.viewer-close').addEventListener('click', () => ui.viewer.close());
ui.viewer.addEventListener('click', (event) => {
  // Clicks on the backdrop land on the <dialog> itself.
  if (event.target === ui.viewer || event.target === ui.viewerBody) ui.viewer.close();
});
ui.viewer.addEventListener('keydown', (event) => {
  if (event.key === 'ArrowLeft') step(-1);
  if (event.key === 'ArrowRight') step(1);
});
ui.viewer.addEventListener('close', () => {
  ui.viewerBody.replaceChildren(); // stops video playback
  if (lastFocus) lastFocus.focus();
});

// ---------- start ----------

async function load() {
  try {
    const response = await fetch('api/tree', { cache: 'no-store' });
    if (!response.ok) throw new Error('HTTP ' + response.status);
    tree = await response.json();
  } catch (err) {
    ui.error.hidden = false;
    console.error('file-host: cannot load tree', err);
    return;
  }
  window.addEventListener('hashchange', route);
  route();
}

load();
