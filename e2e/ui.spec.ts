import { expect, test, type Page } from '@playwright/test';
import type { State } from '../src/bridge';

// Exercise the real React app with a deterministic IPC boundary. No capture devices are opened.
test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const settings = {
      source: 'both',
      folder: 'C:\\recordings',
      theme: 'light',
      shortcut: 'Ctrl+Alt+R',
      mic: '',
      system: '',
      bitrate: 128,
      sounds: false,
      autostart: true,
      expanded: false,
      hud: true,
      exclude: true,
      pauseShortcut: '',
      micShortcut: '',
      systemShortcut: '',
      bothShortcut: '',
      fields: [
        { key: 'title', label: 'Title', type: 'text', required: true, options: [] },
        { key: 'participants', label: 'Participants', type: 'list', required: false, options: [] },
      ],
      template: 'Recording_{yyyyMMdd}_{HHmmss}[ - {title}][ - {participants}]',
    };
    const data: State = {
      settings,
      mode: location.search ? 'recording' : 'idle',
      seconds: 2607,
      micLevel: 0.68,
      systemLevel: 0.74,
      source: 'both',
      fields: { title: 'Daily Standup', participants: 'Ana, Juan, ' },
      suggestions: {},
      pending: [],
      warning: '',
      path: '',
      bytes: 0,
    };
    const sample = 'Recording_20261222_143000 - Daily Standup - Ana, Juan.mp3';
    Object.assign(window, {
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, { request: q }: { request: State & { action: string } }) => {
          if (cmd !== 'dispatch') throw Error(cmd);
          switch (q.action) {
            case 'status':
              break;
            case 'update':
              if (q.source) data.source = q.source;
              data.fields = q.fields;
              break;
            case 'preview':
              return sample;
            case 'save':
              data.settings = q.settings;
              break;
            case 'expand':
              data.settings.expanded = !data.settings.expanded;
              break;
            case 'start':
            case 'resume':
              data.mode = 'recording';
              break;
            case 'pause':
              data.mode = 'paused';
              break;
            case 'stop':
              data.mode = 'idle';
              data.pending.push({
                id: '1',
                fields: data.fields,
                settings: data.settings,
                seconds: data.seconds,
              });
              data.fields = {};
              break;
            case 'finish':
              data.pending = [];
              data.path = settings.folder + '\\' + sample;
              data.bytes = 42760000;
              break;
            case 'show':
              document.title = 'Restored';
              break;
            case 'hide':
              break;
            default:
              throw Error(q.action);
          }
          return structuredClone(data);
        },
      },
    });
  });
});

async function capture(page: Page, name: string) {
  await page.mouse.move(0, 0);
  await page.evaluate(async () => {
    await document.fonts.ready;
    const background = new Image();
    background.src = document.querySelector('main.light') ? '/day.png' : '/night.png';
    await background.decode();
  });
  await page.screenshot({ path: 'artifacts/ui/' + name + '.png', animations: 'disabled' });
}

test('menu, settings, live controls and deferred naming', async ({ page }) => {
  const button = (name: string) => page.getByRole('button', { name, exact: true });
  await page.goto('/');
  await expect(button('Both')).toHaveAttribute('aria-pressed', 'true');
  await capture(page, 'light');
  for (const source of ['Microphone', 'System', 'Both']) {
    await button(source).click();
    await expect(button(source)).toHaveAttribute('aria-pressed', 'true');
    await capture(page, source.toLowerCase());
  }
  await button('Settings').click();
  await capture(page, 'settings');
  await button('File naming').click();
  await expect(page.locator('output')).toContainText('.mp3');
  await capture(page, 'naming');
  await button('General').click();
  await button('dark').click();
  await button('Save').click();
  await expect(button('Start recording')).toBeVisible();
  await capture(page, 'dark');
  await button('Start recording').click();
  await expect(page.getByRole('meter')).toHaveCount(2);
  await capture(page, 'recording');
  await button('Pause').click();
  await expect(page.getByRole('meter').first()).toHaveAttribute('aria-valuenow', '0');
  await button('Resume').click();
  await page.getByLabel('Title').fill('');
  await button('Stop').click();
  await expect(button('Finish')).toBeVisible();
  await capture(page, 'pending');
  await button('Later').click();
  await expect(button('Start recording')).toBeVisible();
  await button('1 pending').click();
  await page.getByLabel('Title *').fill('Daily Standup');
  await button('Finish').click();
  await expect(page.getByText(/\.mp3$/)).toBeVisible();
  await capture(page, 'saved');
  await button('Done').click();
  await page.setViewportSize({ width: 800, height: 540 });
  await capture(page, 'minimum');
});

test('HUD opens compact, expands and pauses', async ({ page }) => {
  await page.setViewportSize({ width: 350, height: 44 });
  await page.goto('/?hud');
  await expect(page.locator('time')).toHaveText('00:43:27');
  await capture(page, 'compact');
  await page.getByRole('button', { name: 'Restore' }).click();
  await expect(page).toHaveTitle('Restored');
  await page.getByLabel('Expand').click();
  await page.setViewportSize({ width: 440, height: 140 });
  await expect(page.getByRole('meter')).toHaveCount(2);
  await capture(page, 'expanded');
  await page.getByRole('button', { name: 'Restore' }).click();
  await page.getByLabel('Pause').click();
  await expect(page.getByLabel('Resume')).toBeVisible();
});
