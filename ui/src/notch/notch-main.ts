/**
 * Entrypoint for the Floating Status Notch secondary Tauri window.
 *
 * @version 1.0.0
 * Changelog:
 * - 1.0.0 (2026-12-13): Initial Svelte 5 mount for FloatingStatusNotch.
 */
import { mount } from 'svelte';
import '../styles/theme-tokens.css';
import FloatingStatusNotch from './FloatingStatusNotch.svelte';

const target = document.getElementById('notch-root');
if (target) {
  mount(FloatingStatusNotch, { target });
}
