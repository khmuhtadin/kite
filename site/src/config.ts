// Where the download buttons point: the newest disk image, as scripts/release.sh uploads it.
export const DOWNLOAD_URL = 'https://dl.khaisa.studio/kite/Kite.dmg';

// The source code.
export const GITHUB_URL = 'https://github.com/khmuhtadin/kite';

// The agents the hero turns through, each with the short chat its card plays.
export const AGENTS = [
  {
    name: 'Claude Code',
    title: 'Copy this page’s style',
    ask: 'Pick up the colors and font from this page, then save them as tokens.',
    answer: 'Found 8 colors and one font, Urbanist. The main accent is magenta #CC0059.',
    question: 'Write the tokens.css file?',
    detail: '~/Projects/kite/ui/tokens.css, inside the project folder',
  },
  {
    name: 'Codex',
    title: 'Fix the failing test',
    ask: 'The checkout test fails on CI. Find out why and fix it.',
    answer: 'The price is rounded twice in cart.ts. One line to change.',
    question: 'Edit src/cart.ts?',
    detail: '~/Projects/shop, inside the project folder',
  },
  {
    name: 'OpenCode',
    title: 'Compare laptop prices',
    ask: 'Compare this laptop on three shops and put the prices in a table.',
    answer: 'Opened three tabs. The lowest price is at the second shop.',
    question: 'Save prices.md to the Desktop?',
    detail: '~/Desktop/prices.md, outside the project folder',
  },
  {
    name: 'Gemini',
    title: 'Fill the sign-up form',
    ask: 'Fill in this form from my notes, but don’t send it.',
    answer: 'Filled 7 fields from notes.md. One is left: the phone number.',
    question: 'Type into the Phone field?',
    detail: 'On this page, from notes.md',
  },
];
