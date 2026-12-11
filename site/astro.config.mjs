// @ts-check
import { defineConfig } from 'astro/config';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
  site: 'https://kite.khaisa.studio',
  vite: { plugins: [tailwindcss()] },
});
