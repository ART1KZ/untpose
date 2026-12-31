// The words of the page: they are written while building, so that it can be read and searched before anything moves.
import { MOVEMENTS } from '../movements.js';
import { from, SHELVES } from './shelves.js';

export function tiles(seconds) {
  return SHELVES.map(({ name, about, waits, files }) => `<section class="shelf" aria-labelledby="${name}">
<div class="tile head"><h2 id="${name}">${name}</h2><p>${about}</p></div>
${files.map(file => {
  const { word, colour } = MOVEMENTS.find(m => m.file === file);
  return `<article class="tile" data-colour="${colour}" data-file="${file}"${waits ? ' data-waits' : ''}><canvas aria-hidden="true"></canvas><h3>${word}</h3><p><a href="${file}.vrma" download><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2v8M4.5 7 8 10.5 11.5 7M3 14h10"/></svg>${file}.vrma</a><small>${seconds[file].toFixed(1)} s. ${from(file)}</small></p></article>`;
}).join('\n')}
</section>`).join('\n');
}
