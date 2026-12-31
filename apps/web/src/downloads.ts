import { version } from '../package.json';

const releases = 'https://github.com/stormixlabs/ink/releases';
export const release = releases + '/latest';
export const tag = `v${version}`;
export const releaseNotes = `${releases}/tag/${tag}`;
export const installers = {
  windows: release + '/download/Ink-Setup-Windows-x64.exe',
  mac: release + '/download/Ink-macOS-arm64.dmg',
};
export const blenderAddOn = release + '/download/Ink-Blender-Add-on.zip';
export const figmaPlugin = release + '/download/Ink-Figma-Plugin.zip';
