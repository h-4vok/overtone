import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import type { State } from './bridge';
import * as bridge from './bridge';
import App from './App';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('./bridge', async (real) => ({ ...(await real<typeof bridge>()), isHud: false }));

vi.setConfig({ testTimeout: 20000 });
const settings = {
  source: 'both',
  theme: 'light',
  sounds: false,
  bitrate: 128,
  mic: '',
  system: '',
  expanded: false,
  hud: true,
  folder: 'Home',
  autostart: false,
  exclude: true,
  shortcut: 'Ctrl+Alt+R',
  pauseShortcut: '',
  micShortcut: '',
  systemShortcut: '',
  bothShortcut: '',
  template: 'Recording_{yyyyMMdd}_{HHmmss}[ - {title}][ - {participants}]',
  fields: [
    { key: 'title', label: 'Title', type: 'text', required: true, options: [] },
    { key: 'participants', label: 'Participants', type: 'list', required: false, options: [] },
  ],
};
const get = (name: string) => screen.getByRole('button', { name });
const click = (name: string) =>
  act(async () => {
    fireEvent.click(get(name));
  });
const input = (name: string, value: string) =>
  act(async () => {
    fireEvent.change(screen.getByLabelText(name), { target: { value } });
  });
const tick = (ms = 100) =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
let data: State;
let sent: string[];

beforeEach(() => {
  vi.useFakeTimers();
  sent = [];
  data = {
    mode: 'idle',
    seconds: 3661,
    source: 'both',
    settings: structuredClone(settings),
    fields: {},
    micLevel: 0.35,
    systemLevel: 0.92,
    warning: '',
    path: '',
    pending: [],
    bytes: 1048576,
    suggestions: { participants: ['Ana', 'Juan'] },
  };
  vi.mocked(invoke).mockImplementation(async (_, args) => {
    const request = (args as { request: State & { action: string } }).request;
    sent.push(request.action);
    switch (request.action) {
      case 'start':
      case 'resume':
        data.mode = 'recording';
        break;
      case 'pause':
        data.mode = 'paused';
        break;
      case 'stop':
        data.mode = 'idle';
        if (!data.fields.title)
          data.pending.push({
            id: 'test',
            settings: data.settings,
            fields: data.fields,
            seconds: data.seconds,
          });
        else data.path = 'done.mp3';
        break;
      case 'finish':
        if (!request.fields.title) throw 'Missing title';
        data.pending = [];
        data.path = 'done.mp3';
        break;
      case 'expand':
        data.settings.expanded = !data.settings.expanded;
        break;
      case 'update':
        if (request.source) data.source = request.source;
        if (request.fields) data.fields = request.fields;
        break;
      case 'save':
        data.settings = request.settings;
        break;
      case 'folder':
        return 'Music';
      case 'preview':
        return 'Daily Standup.mp3';
      case 'devices':
        return { mic: ['Mic 1'], system: ['Out'] };
    }
    return structuredClone(data);
  });
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function mount() {
  await act(async () => {
    render(<App />);
  });
}

it('updates the source and list chips before recording', async () => {
  await mount();
  await click('Home');
  await click('Microphone');
  expect(data.source).toBe('mic');
  await click('System');
  await click('Both');
  await input('Title', 'Test');
  await input('Participants', 'Juan');
  fireEvent.keyDown(screen.getByLabelText('Participants'), { key: 'Enter' });
  await tick();
  await input('Participants', 'Ana');
  fireEvent.blur(screen.getByLabelText('Participants'));
  await tick();
  await click('Remove Juan');
  fireEvent.keyDown(screen.getByLabelText('Participants'), { key: 'Backspace' });
  await tick();
  expect(data.fields.participants).toBe('Ana');
});

it('edits metadata, pauses and resumes, and opens the saved file folder', async () => {
  await mount();
  await click('Start recording');
  expect(screen.getByText('01:01:01')).toBeTruthy();
  expect(screen.getAllByRole('meter')).toHaveLength(2);
  await input('Title', 'Standup');
  await click('Minimize to HUD');
  await click('Pause');
  expect(data.mode).toBe('paused');
  await click('Resume');
  await click('Stop');
  expect(screen.getByText('1.00 MB')).toBeTruthy();
  await click('Open folder');
  await click('Minimize');
  await click('Close');
  expect(sent).toContain('openFolder');
  expect(sent).toContain('hud');
});

it('preserves unfinished files and checks required fields when finishing', async () => {
  data.settings.fields.push({
    key: 'kind',
    label: 'Type',
    type: 'select',
    required: false,
    options: ['Call'],
  });
  await mount();
  await input('Type', 'Call');
  await click('Start recording');
  await click('Stop');
  await click('Later');
  expect(get('Start recording')).toBeTruthy();
  await click('1 pending');
  await click('Finish');
  expect(screen.getByRole('alert').textContent).toContain('Missing title');
  fireEvent.click(screen.getByRole('alert'));
  await input('Title *', 'Catch-up');
  await click('Finish');
  await click('Done');
  expect(data.pending).toHaveLength(0);
});

it('does not queue sounds on a suspended context or block recording on audio errors', async () => {
  const resume = vi.fn();
  const close = vi.fn();
  vi.stubGlobal(
    'AudioContext',
    class {
      state = 'suspended';
      close = close;
      resume() {
        this.state = 'running';
        resume();
      }
      createOscillator() {
        throw Error('no output device');
      }
    },
  );
  data.settings.sounds = true;
  await mount();
  await click('Microphone');
  expect(resume).toHaveBeenCalledOnce();
  await click('Both');
  expect(close).toHaveBeenCalledOnce();
  await click('Start recording');
  expect(data.mode).toBe('recording');
});

function mockAudio() {
  const start = vi.fn();
  const close = vi.fn();
  vi.stubGlobal(
    'AudioContext',
    class {
      close = close;
      currentTime = 0;
      frequency = { setValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn() };
      gain = this.frequency;
      createOscillator() {
        return this;
      }
      createGain() {
        return this;
      }
      connect() {
        return this;
      }
      start = start;
      stop() {}
    },
  );
  return { close, start };
}

it('recognizes external stop, plays a save cue after recording and hides', async () => {
  const { start } = mockAudio();
  data.settings.sounds = true;
  data.mode = 'recording';
  await mount();
  data.mode = 'idle';
  data.path = 'done.mp3';
  await tick();
  expect(start).toHaveBeenCalledTimes(4);
  await tick(3500);
  expect(sent).toContain('hide');
});

it('shows both HUD layouts, source-specific meters, pause and restore', async () => {
  vi.spyOn(bridge, 'isHud', 'get').mockReturnValue(true);
  data.mode = 'recording';
  data.source = 'mic';
  await mount();
  await click('Expand');
  expect(screen.getAllByRole('meter')).toHaveLength(1);
  await click('Restore');
  await click('Pause');
  await click('Collapse');
  await click('Restore');
  expect(sent.filter((action) => action === 'show')).toHaveLength(2);
});

it('saves tray, sound, device, HUD and shortcut choices', async () => {
  await mount();
  await click('Settings');
  await click('Back');
  await click('Settings');
  fireEvent.click(screen.getByRole('switch', { name: 'Launch at sign-in' }));
  await click('dark');
  await input('Output folder', 'Test');
  await click('Browse');
  await input('Default source', 'system');
  await click('Audio');
  await input('Microphone', 'Mic 1');
  await input('MP3 bitrate', '256');
  await click('HUD');
  fireEvent.click(screen.getByRole('switch', { name: 'Expanded HUD' }));
  await click('Shortcuts');
  await input('Pause / resume', 'Ctrl+Alt+P');
  await click('Save');
  expect(data.settings).toMatchObject({
    theme: 'dark',
    folder: 'Music',
    source: 'system',
    mic: 'Mic 1',
    bitrate: 256,
    expanded: true,
    pauseShortcut: 'Ctrl+Alt+P',
    autostart: true,
  });
});

it('edits, reorders, previews and removes template fields', async () => {
  await mount();
  await click('Settings');
  await click('File naming');
  await input('Template', 'custom');
  await input('Template', 'assistant');
  await click('Add field');
  fireEvent.change(screen.getAllByLabelText('Field label')[2], { target: { value: 'Project' } });
  fireEvent.change(screen.getAllByLabelText('Field type')[2], { target: { value: 'select' } });
  await click('Save');
  expect(screen.getByRole('alert').textContent).toContain('option');
  await input('Options', 'A, B,,B');
  fireEvent.click(screen.getAllByRole('checkbox')[2]);
  const handles = screen.getAllByLabelText('Reorder');
  fireEvent.keyDown(handles[2], { key: 'ArrowUp' });
  fireEvent.keyDown(handles[1], { key: 'ArrowDown' });
  fireEvent.dragStart(handles[2]);
  fireEvent.dragOver(handles[0]);
  fireEvent.drop(handles[0]);
  await click('Delete Participants');
  await input('Filename template', 'test_');
  await click('{duration}');
  expect(screen.getByText('Daily Standup.mp3')).toBeTruthy();
  await click('Save');
  expect(data.settings.fields[0]).toMatchObject({
    label: 'Project',
    required: true,
    options: ['A', 'B'],
  });
  expect(data.settings.template).toBe('test_{duration}');
});

it('opens the chosen pending file, including its original fields', async () => {
  data.pending = ['First', 'Second'].map((title) => ({
    id: title,
    fields: { title },
    settings,
    seconds: 20,
  }));
  await mount();
  await input('Pending recordings', 'Second');
  expect(screen.getByDisplayValue('Second')).toBeTruthy();
});

it('ignores a stale poll and skips hidden-window polling', async () => {
  vi.stubGlobal('matchMedia', () => ({ matches: true }));
  data.settings.theme = 'system';
  await mount();
  const snapshot = structuredClone(data);
  vi.mocked(invoke).mockImplementationOnce(
    () => new Promise((resolve) => setTimeout(() => resolve(snapshot), 150)),
  );
  await tick(200);
  await click('Start recording');
  await tick(50);
  expect(get('Stop')).toBeTruthy();
  const count = sent.length;
  vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
  await tick();
  expect(sent).toHaveLength(count);
});
it('uses distinct opt-in cues and cuts them before local or external capture', async () => {
  const { start, close } = mockAudio();
  await mount();
  fireEvent.pointerOver(get('Both'));
  expect(start).not.toHaveBeenCalled();
  await click('Settings');
  fireEvent.click(screen.getByRole('switch', { name: 'Interface sounds' }));
  await click('Save');
  expect(start).toHaveBeenCalledTimes(4);
  await tick();
  fireEvent.pointerOver(get('Microphone'));
  fireEvent.pointerOver(get('Both'));
  expect(start).toHaveBeenCalledTimes(5);
  await click('Microphone');
  expect(start).toHaveBeenCalledTimes(7);
  await click('Settings');
  expect(start).toHaveBeenCalledTimes(10);
  await click('Back');
  expect(start).toHaveBeenCalledTimes(13);
  const snapshot = structuredClone(data);
  vi.mocked(invoke).mockImplementationOnce(
    () => new Promise((resolve) => setTimeout(() => resolve(snapshot), 800)),
  );
  await tick();
  window.dispatchEvent(new Event('overtone-before-capture'));
  expect(close).toHaveBeenCalledTimes(1);
  await tick(799);
  fireEvent.pointerOver(get('Both'));
  expect(start).toHaveBeenCalledTimes(13);
  await tick(500);
  fireEvent.pointerOver(get('Start recording'));
  expect(start).toHaveBeenCalledTimes(14);
  await click('Start recording');
  expect(close).toHaveBeenCalledTimes(2);
  fireEvent.pointerOver(get('Pause'));
  await click('Pause');
  await click('Resume');
  expect(start).toHaveBeenCalledTimes(14);
});
it('updates both meters independently without rebuilding the waveform or replacing the title', async () => {
  data.mode = 'recording';
  await mount();
  await input('Title', 'Design review');
  const mic = document.querySelector<HTMLElement>('.wave .ice');
  const system = document.querySelector<HTMLElement>('.wave .fire');
  if (!mic || !system) throw Error('Missing waveform');
  const artwork = mic.innerHTML;
  const first = mic.style.transform;
  const second = system.style.transform;
  data.micLevel = 0.01;
  await tick();
  expect(mic.style.transform).not.toBe(first);
  expect(system.style.transform).toBe(second);
  data.systemLevel = 0.03;
  await tick(34);
  expect(system.style.transform).not.toBe(second);
  expect(document.querySelector('.wave .ice')).toBe(mic);
  expect(mic.innerHTML).toBe(artwork);
  expect(screen.getByLabelText<HTMLInputElement>('Title').value).toBe('Design review');
});
