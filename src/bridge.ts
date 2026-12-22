import { invoke } from '@tauri-apps/api/core';

export type Field = {
  key: string;
  label: string;
  type: string;
  required: boolean;
  options: string[];
};

export type Settings = {
  folder: string;
  source: string;
  mic: string;
  system: string;
  bitrate: number;
  theme: string;
  sounds: boolean;
  autostart: boolean;
  hud: boolean;
  expanded: boolean;
  exclude: boolean;
  shortcut: string;
  pauseShortcut: string;
  micShortcut: string;
  systemShortcut: string;
  bothShortcut: string;
  template: string;
  fields: Field[];
};

export type State = {
  mode: 'idle' | 'recording' | 'paused';
  seconds: number;
  micLevel: number;
  systemLevel: number;
  warning: string;
  source: string;
  fields: Record<string, string>;
  settings: Settings;
  pending: {
    id: string;
    stamp?: string;
    fields: Record<string, string>;
    seconds: number;
    settings: Settings;
  }[];
  suggestions: Record<string, string[]>;
  path: string;
  bytes: number;
};

type Responses = { devices: { mic: string[]; system: string[] }; folder: string; preview: string };
export const isHud = location.search === '?hud';
export const call = <T extends string>(action: T, args?: Record<string, unknown>) =>
  invoke<T extends keyof Responses ? Responses[T] : State>('dispatch', {
    request: { action, ...args },
  });
