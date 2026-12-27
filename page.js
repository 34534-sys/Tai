// The page works without this: all three systems are then shown one after another.
const systems = ['mac', 'windows', 'linux'];
const links = [...document.querySelectorAll('.pick a')];
function choose(system) {
  for (const name of systems) document.getElementById(name).hidden = name !== system;
  for (const link of links) {
    if (link.hash === '#' + system) link.setAttribute('aria-current', 'true');
    else link.removeAttribute('aria-current');
  }
}
const agent = navigator.userAgent;
const guess = /Windows/.test(agent) ? 'windows' : /Linux|X11/.test(agent) && !/Android/.test(agent) ? 'linux' : 'mac';
const asked = () => systems.find((name) => location.hash === '#' + name);
choose(asked() || guess);
addEventListener('hashchange', () => { if (asked()) choose(asked()); });
for (const link of links) link.addEventListener('click', () => choose(link.hash.slice(1)));

for (const block of document.querySelectorAll('[data-copy]')) {
  const button = document.createElement('button');
  const text = block.querySelector('pre');
  button.type = 'button';
  button.textContent = block.dataset.copy;
  button.setAttribute('aria-live', 'polite');
  button.onclick = async () => {
    try {
      await navigator.clipboard.writeText(text.textContent);
      button.textContent = block.dataset.copied;
    } catch {
      getSelection().selectAllChildren(text);
      button.textContent = block.dataset.selected;
    }
    setTimeout(() => { button.textContent = block.dataset.copy; }, 2500);
  };
  block.append(button);
}
