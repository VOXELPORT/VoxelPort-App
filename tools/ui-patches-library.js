'use strict';

module.exports = [
  {
    file: 'index.html',
    find: '</head>',
    replace: '  <link rel="stylesheet" href="library-world.css" />\n</head>',
  },
  {
    file: 'library.js',
    find: "    const info = document.createElement('div');",
    replace: `    const ram = profile.maxRamMb;
    const memory = !window.VPBedrockServer.isProfile(profile) && Number.isFinite(ram) && ram > 0
      ? ' · ' + (ram % 1024 === 0 ? (ram / 1024) + ' GB' : ram + ' MB') + ' RAM'
      : '';
    const info = document.createElement('div');`,
  },
  {
    file: 'library.js',
    find: '${escapeHtml(profile.version)}</div>',
    replace: '${escapeHtml(profile.version)}${memory}</div>',
  },
];
