// What this page can make a character do: the word, the recording or example of untpose behind it, the colour of the studio.
export const MOVEMENTS = [
  ['win', 'cheering', 'yellow'], ['laugh', 'laughing', 'orange'], ['cry', 'crying', 'blue'], ['wave', 'greeting-man', 'green'],
  ['punch', 'punch', 'orange'], ['get scared', 'cowering', 'purple'], ['get angry', 'angry', 'pink'], ['kick', 'kick', 'orange'],
  ['stand still', 'standing', 'green'], ['be a zombie', 'zombie', 'blue'], ['fold arms', 'arms-folded', 'yellow'],
  ['shrug', 'shrugging', 'green'], ['think', 'thinking', 'purple'], ['blush', 'embarrassed', 'pink'], ['walk', 'walking', 'yellow'],
  ['be surprised', 'surprised', 'pink'], ['say no', 'refusing', 'blue'], ['fall', 'falling', 'orange'], ['get up', 'getting-up', 'green'],
  ['bow', 'bow', 'purple'], ['worry', 'worried', 'pink'], ['hurry', 'hurrying', 'green'], ['limp', 'limping', 'orange'],
  ['stretch', 'stretching', 'purple'], ['explain', 'explaining', 'orange'], ['calm down', 'relieved', 'blue'], ['stagger', 'staggering', 'pink'],
  ['get hurt', 'hurt', 'green'], ['collapse', 'collapsing', 'yellow'], ['crawl', 'crawling', 'orange'], ['show the way', 'presenting', 'yellow'],
  ['trudge', 'trudging', 'blue'], ['sway', 'swaying', 'purple'], ['land', 'landing', 'green'], ['grieve', 'grieving', 'purple'],
  ['sit down', 'sitting-on-the-floor', 'purple'], ['lie down', 'lying-down', 'blue'],
  ['mope', 'downcast', 'blue'], ['be pleased', 'pleased', 'yellow'], ['sulk', 'sulking', 'pink'], ['get tipsy', 'tipsy', 'purple'],
  ['stand at ease', 'at-ease', 'green'], ['feel old', 'hunched', 'orange'],
].map(([word, file, colour]) => ({ word, file, colour }));
