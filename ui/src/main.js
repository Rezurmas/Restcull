import { mount } from 'svelte';
import App from './App.svelte';
import { runSplash, shouldSplash } from './splash.js';

// the app is mounted right away (it loads in the background); the splash animation covers it and fades out
export default mount(App, { target: document.getElementById('app') });
if (shouldSplash()) runSplash();
