import React from 'react';

export const ICON_PATHS = {
  library: 'M4 4h16v16H4z M9 4v16 M14 4v16',
  bot: 'M5 7h14v12H5z M12 3v4 M9 12h.01 M15 12h.01 M9 16h6',
  settings:
    'M12 3v3 M12 18v3 M3 12h3 M18 12h3 M5.6 5.6l2.1 2.1 M16.3 16.3l2.1 2.1 M5.6 18.4l2.1-2.1 M16.3 7.7l2.1-2.1 M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0',
  folder: 'M3 6h7l2 2h9v12H3z',
  file: 'M5 3h9l5 5v13H5z M14 3v5h5 M8 12h8 M8 16h8',
  search: 'M16 10a6 6 0 1 1-12 0 6 6 0 0 1 12 0 M14.5 14.5l5 5',
  filter: 'M4 6h16 M7 12h10 M10 18h4',
  plus: 'M12 5v14 M5 12h14',
  more: 'M5 12h.01 M12 12h.01 M19 12h.01',
  close: 'M6 6l12 12 M18 6L6 18',
  arrow: 'M19 12H5 M11 6l-6 6 6 6',
  collapse: 'M3 4h18v16H3z M9 4v16 M16 8l-4 4 4 4',
  expand: 'M3 4h18v16H3z M9 4v16 M12 8l4 4-4 4',
  check: 'M5 12l4 4L19 6',
  chev: 'M9 6l6 6-6 6',
  down: 'M6 9l6 6 6-6',
  upload: 'M12 16V4 M7 9l5-5 5 5 M4 15v5h16v-5',
  download: 'M12 4v12 M7 11l5 5 5-5 M4 17v3h16v-3',
  refresh: 'M20 9a8 8 0 1 0 0 6 M20 3v6h-6',
  edit: 'M4 20l1-5L16 4l4 4L9 19z M14 6l4 4',
  trash: 'M4 7h16 M9 7V4h6v3 M6 7l1 13h10l1-13 M10 11v5 M14 11v5',
  warning: 'M12 3l10 18H2z M12 9v5 M12 17h.01',
  terminal: 'M3 5h18v14H3z M6 9l3 3-3 3 M12 15h5',
  clock: 'M20 12a8 8 0 1 1-16 0 8 8 0 0 1 16 0 M12 7v5l3 2',
  info: 'M20 12a8 8 0 1 1-16 0 8 8 0 0 1 16 0 M12 10v6 M12 7h.01',
  copy: 'M8 8h12v12H8z M16 8V4H4v12h4',
  store:
    'M3 9h18l-2-5H5z M4 9v11h16V9 M9 20v-6h6v6 M3 9q0 4 4 3q3 0 5-3q2 3 5 3q4 1 4-3',
  user: 'M12 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8 M4 21v-2a8 8 0 0 1 16 0v2',
} as const;

export type IconName = keyof typeof ICON_PATHS;

export const Icon: React.FC<{ name: IconName }> = ({ name }) => (
  <svg
    className="ico"
    xmlns="http://www.w3.org/2000/svg"
    viewBox="0 0 24 24"
    aria-hidden="true"
  >
    <path d={ICON_PATHS[name] || ICON_PATHS.file} />
  </svg>
);
