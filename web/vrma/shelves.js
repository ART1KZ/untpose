// The movements in the order of the page that gives them away one by one: which stand together and who is behind each.
// No two neighbours have the same colour.
export const SHELVES = [
  { name: 'Waiting', about: 'For somebody nobody is talking to right now. Play these there and back again and they never end.', waits: true,
    files: ['standing', 'arms-folded', 'zombie', 'tipsy', 'at-ease', 'sulking', 'hunched', 'downcast', 'pleased'] },
  { name: 'Feeling', about: 'The face plays along, on every VRM that has one.',
    files: ['cheering', 'crying', 'laughing', 'cowering', 'surprised', 'relieved', 'angry', 'hurt', 'embarrassed', 'grieving', 'worried', 'swaying'] },
  { name: 'Talking', about: 'Hands for whoever is saying something.',
    files: ['greeting-man', 'refusing', 'explaining', 'thinking', 'presenting', 'bow', 'shrugging'] },
  { name: 'Moving', about: 'To somewhere, or down to the floor and up again.',
    files: ['punch', 'walking', 'trudging', 'kick', 'hurrying', 'stretching', 'falling', 'landing', 'staggering', 'limping', 'collapsing', 'getting-up', 'crawling', 'lying-down', 'sitting-on-the-floor'] },
];

const FROM = {
  'Rocketbox, MIT': ['cheering', 'laughing', 'greeting-man', 'angry', 'shrugging', 'thinking', 'embarrassed', 'refusing', 'stretching', 'explaining', 'presenting', 'standing'],
  'CMU, free to use': ['cowering', 'crying', 'walking', 'getting-up', 'hurrying', 'limping', 'staggering', 'crawling', 'trudging', 'swaying', 'grieving', 'sitting-on-the-floor', 'lying-down', 'worried'],
  'Haley Tuffles, free': ['surprised', 'falling', 'relieved', 'hurt', 'collapsing', 'landing'],
  '100STYLE, CC BY 4.0': ['zombie', 'arms-folded', 'hunched', 'tipsy', 'at-ease', 'downcast', 'pleased', 'sulking'],
  'Set by hand, MIT': ['punch', 'kick', 'bow'],
};
export const from = file => Object.keys(FROM).find(who => FROM[who].includes(file));
