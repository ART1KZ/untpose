// The movements in the order of the page that gives them away one by one: which stand together and who is behind each.
// No two neighbours have the same colour.
export const SHELVES = [
  { name: 'Waiting', about: 'Idles. Play them as a ping-pong loop, forwards and back again, and they never end.', waits: true,
    files: ['standing', 'arms-folded', 'zombie', 'tipsy', 'at-ease', 'sulking', 'hunched', 'downcast', 'pleased'] },
  { name: 'Feeling', about: 'The face plays along, on every VRM that has one.',
    files: ['cheering', 'crying', 'laughing', 'cowering', 'surprised', 'relieved', 'angry', 'hurt', 'embarrassed', 'grieving', 'worried', 'swaying'] },
  { name: 'Talking', about: 'Hands for whoever is saying something.',
    files: ['greeting-man', 'refusing', 'explaining', 'thinking', 'presenting', 'bow', 'shrugging'] },
  { name: 'Moving', about: 'Walks, falls and getting up again, a punch and a kick.',
    files: ['punch', 'walking', 'trudging', 'kick', 'hurrying', 'stretching', 'falling', 'landing', 'staggering', 'limping', 'collapsing', 'getting-up', 'crawling', 'lying-down', 'sitting-on-the-floor'] },
];

/** What is written into the file itself, for whoever finds it without this page. */
const FULL = {
  'Rocketbox, MIT': 'Microsoft Rocketbox avatar library, Copyright (c) 2020 Microsoft Corporation, MIT license',
  'CMU, free to use': 'Carnegie Mellon University Graphics Lab Motion Capture Database, http://mocap.cs.cmu.edu, created with funding from NSF EIA-0196217. Free for all uses, but the data itself may not be sold',
  'Haley Tuffles, free': '3D Motion Capture Pack by Haley Tuffles, https://haleytuffles.com/motioncapture, free for all uses',
  '100STYLE, CC BY 4.0': '100STYLE dataset by Ian Mason, Sebastian Starke and Taku Komura, https://www.ianxmason.com/100style/, CC BY 4.0, https://creativecommons.org/licenses/by/4.0/. Cut and put on another body',
  'Set by hand, MIT': 'untpose, https://github.com/ART1KZ/untpose, MIT license',
};
const FROM = {
  'Rocketbox, MIT': ['cheering', 'laughing', 'greeting-man', 'angry', 'shrugging', 'thinking', 'embarrassed', 'refusing', 'stretching', 'explaining', 'presenting', 'standing'],
  'CMU, free to use': ['cowering', 'crying', 'walking', 'getting-up', 'hurrying', 'limping', 'staggering', 'crawling', 'trudging', 'swaying', 'grieving', 'sitting-on-the-floor', 'lying-down', 'worried'],
  'Haley Tuffles, free': ['surprised', 'falling', 'relieved', 'hurt', 'collapsing', 'landing'],
  '100STYLE, CC BY 4.0': ['zombie', 'arms-folded', 'hunched', 'tipsy', 'at-ease', 'downcast', 'pleased', 'sulking'],
  'Set by hand, MIT': ['punch', 'kick', 'bow'],
};
export const from = file => Object.keys(FROM).find(who => FROM[who].includes(file));
export const credit = file => FULL[from(file)];
