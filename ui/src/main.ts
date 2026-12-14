/**
 * @version 1.0.1
 * Changelog:
 * - 1.0.1 (2026-12-13): Switch design token import to theme-tokens.css.
 * - 1.0.0 (2026-12-13): Initial Svelte 5 mount entry for SAM UI.
 */
import { mount } from 'svelte';
import './styles/theme-tokens.css';
import App from './App.svelte';

const target = document.getElementById('app');
if (!target) {
  throw new Error('Failed to locate #app mount container.');
}

const app = mount(App, { target });

export default app;
