import { useEffect, useRef, useState } from 'react';
import {
  Check,
  File,
  Folder,
  GripVertical,
  Keyboard,
  Maximize,
  Plus,
  Settings,
  Trash2,
  Volume2,
} from 'lucide-react';
import { call, type Field, type Settings as Config } from './bridge';

export const sources = { mic: 'Microphone', system: 'System', both: 'Both' };
const tabs = {
  General: Settings,
  Audio: Volume2,
  'File naming': File,
  Shortcuts: Keyboard,
  HUD: Maximize,
};
const shortcuts = {
  shortcut: 'Start / stop',
  pauseShortcut: 'Pause / resume',
  micShortcut: 'Start microphone',
  systemShortcut: 'Start system',
  bothShortcut: 'Start both',
} as const;
const assistant = 'Recording_{yyyyMMdd}_{HHmmss}[ - {title}][ - {participants}]';

function Naming({ settings, change }: { settings: Config; change: (v: Partial<Config>) => void }) {
  const { fields, template } = settings;
  const [preview, setPreview] = useState('');
  const [custom, setCustom] = useState(template !== assistant);
  const dragging = useRef(0);
  useEffect(() => {
    let active = true;
    const values = Object.fromEntries(fields.map((f) => [f.key, f.options[0] || f.label]));
    const sample = { title: 'Daily Standup', participants: 'Ana, Juan' };
    call('preview', { settings, fields: { ...values, ...sample } })
      .catch(String)
      .then((text) => {
        if (active) setPreview(text);
      });
    return () => {
      active = false;
    };
  }, [settings, fields]);
  function replace(i: number, patch: Partial<Field>) {
    change({ fields: fields.map((field, j) => (i === j ? { ...field, ...patch } : field)) });
  }
  function move(from: number, to: number) {
    const next = [...fields];
    next.splice(to, 0, next.splice(from, 1)[0]);
    change({ fields: next });
  }
  function add() {
    let n = fields.length + 1;
    while (fields.some((f) => f.key === 'field' + n)) n++;
    const key = 'field' + n;
    change({
      fields: [...fields, { key, label: 'Field ' + n, type: 'text', required: false, options: [] }],
      template: template + '[ - {' + key + '}]',
    });
    setCustom(true);
  }
  return (
    <div className="naming">
      <label>
        Template
        <select
          value={custom ? 'custom' : 'assistant'}
          onChange={(e) => {
            setCustom(e.target.value === 'custom');
            if (e.target.value === 'assistant') change({ template: assistant });
          }}
        >
          <option value="assistant">Recording Assistant</option>
          <option value="custom">Custom</option>
        </select>
      </label>
      <div className="field-list">
        {fields.map((field, i) => (
          <div
            key={i}
            className="definition"
            onDragOver={(e) => e.preventDefault()}
            onDrop={() => move(dragging.current, i)}
          >
            <button
              draggable
              aria-label="Reorder"
              title="Drag or use arrow keys"
              onDragStart={() => {
                dragging.current = i;
              }}
              onKeyDown={(e) => {
                if (e.key === 'ArrowUp' && i) move(i, i - 1);
                if (e.key === 'ArrowDown' && i < fields.length - 1) move(i, i + 1);
              }}
            >
              <GripVertical />
            </button>
            <input
              aria-label="Field label"
              value={field.label}
              onChange={(e) => replace(i, { label: e.target.value })}
            />
            <select
              aria-label="Field type"
              value={field.type}
              onChange={(e) => replace(i, { type: e.target.value })}
            >
              <option value="text">Text</option>
              <option value="list">List</option>
              <option value="select">Select</option>
            </select>
            <label>
              <input
                type="checkbox"
                checked={field.required}
                onChange={(e) => replace(i, { required: e.target.checked })}
              />
              Required
            </label>
            <button
              aria-label={'Delete ' + field.label}
              onClick={() => {
                change({
                  fields: fields.filter((_, j) => i !== j),
                  template: template.replaceAll('[ - {' + field.key + '}]', ''),
                });
                setCustom(true);
              }}
            >
              <Trash2 />
            </button>
            {field.type === 'select' && (
              <input
                aria-label="Options"
                placeholder="Comma-separated options"
                className="options"
                value={field.options.join(',')}
                onChange={(e) => replace(i, { options: e.target.value.split(',') })}
              />
            )}
          </div>
        ))}
      </div>
      <button className="plate add" onClick={add}>
        <Plus /> Add field
      </button>
      <input
        aria-label="Filename template"
        value={template}
        onChange={(e) => {
          change({ template: e.target.value });
          setCustom(true);
        }}
      />
      <div className="tokens">
        {['yyyyMMdd', 'HHmmss', 'source', 'duration', 'counter', ...fields.map((f) => f.key)].map(
          (key) => (
            <button
              key={key}
              title={'Insert {' + key + '}'}
              onClick={() => {
                change({ template: template + '{' + key + '}' });
                setCustom(true);
              }}
            >
              {'{' + key + '}'}
            </button>
          ),
        )}
      </div>
      <label>
        Preview <output title={preview}>{preview}</output>
      </label>
      {custom && <p>Wrap optional sections in square brackets, e.g. [ - {'{title}'}].</p>}
    </div>
  );
}

type Props = { initial: Config; save: (cfg: Config) => void; fail: (e: unknown) => void };

export default function SettingsView({ initial, save, fail }: Props) {
  const [tab, setTab] = useState('General');
  const [settings, setSettings] = useState(initial);
  const [devices, setDevices] = useState<{ mic: string[]; system: string[] }>({
    mic: [],
    system: [],
  });
  useEffect(() => {
    if (tab === 'Audio') call('devices').then(setDevices).catch(fail);
  }, [tab, fail]);
  const change = (patch: Partial<Config>) => setSettings((current) => ({ ...current, ...patch }));
  const toggle = (text: string, key?: 'autostart' | 'sounds' | 'hud' | 'expanded' | 'exclude') => {
    const on = key ? settings[key] : true;
    return (
      <div>
        {text}
        <button
          className="toggle"
          role="switch"
          aria-label={text}
          aria-checked={on}
          disabled={!key}
          onClick={() => key && change({ [key]: !on })}
        >
          {on ? 'On' : 'Off'}
        </button>
      </div>
    );
  };
  function submit() {
    const fields = settings.fields.map((f) => ({
      ...f,
      label: f.label.trim(),
      options: [...new Set(f.options.map((o) => o.trim()).filter(Boolean))],
    }));
    if (fields.some((f) => !f.label || (f.type === 'select' && !f.options.length))) {
      return fail('Each field needs a name and each select field needs at least one option.');
    }
    save({ ...settings, fields });
  }
  return (
    <section className="settings">
      <h1>Settings</h1>
      <div className="panel">
        <nav>
          {Object.entries(tabs).map(([name, Icon]) => (
            <button
              className="plate"
              key={name}
              aria-pressed={tab === name}
              onClick={() => setTab(name)}
            >
              <Icon /> {name}
            </button>
          ))}
        </nav>
        <section key={tab} className="pane">
          {tab === 'General' && (
            <>
              {toggle('Launch at sign-in', 'autostart')}
              {toggle('Minimize to tray')}
              {toggle('Interface sounds', 'sounds')}
              <div>
                Theme
                <span className="themes">
                  {['light', 'dark', 'system'].map((theme) => (
                    <button
                      className="plate"
                      key={theme}
                      aria-pressed={settings.theme === theme}
                      onClick={() => change({ theme })}
                    >
                      {theme}
                    </button>
                  ))}
                </span>
              </div>
              <div>
                Output folder
                <div className="folder">
                  <input
                    aria-label="Output folder"
                    value={settings.folder}
                    onChange={(e) => change({ folder: e.target.value })}
                  />
                  <button
                    className="plate"
                    aria-label="Browse"
                    onClick={() =>
                      call('folder')
                        .then((folder) => {
                          if (folder) change({ folder });
                        })
                        .catch(fail)
                    }
                  >
                    <Folder />
                  </button>
                </div>
              </div>
              <label>
                Default source
                <select
                  value={settings.source}
                  onChange={(e) => change({ source: e.target.value })}
                >
                  {Object.entries(sources).map(([key, label]) => (
                    <option key={key} value={key}>
                      {label}
                    </option>
                  ))}
                </select>
              </label>
            </>
          )}
          {tab === 'Audio' && (
            <>
              {(['mic', 'system'] as const).map((key) => (
                <label key={key}>
                  {sources[key]}
                  <select value={settings[key]} onChange={(e) => change({ [key]: e.target.value })}>
                    <option value="">System default</option>
                    {[...new Set([settings[key], ...devices[key]])].filter(Boolean).map((name) => (
                      <option key={name}>{name}</option>
                    ))}
                  </select>
                </label>
              ))}
              <label>
                MP3 bitrate
                <select
                  value={settings.bitrate}
                  onChange={(e) => change({ bitrate: Number(e.target.value) })}
                >
                  {[64, 96, 128, 160, 192, 224, 256, 320].map((rate) => (
                    <option key={rate} value={rate}>
                      {rate} kbps
                    </option>
                  ))}
                </select>
              </label>
            </>
          )}
          {tab === 'Shortcuts' && (
            <>
              {(Object.keys(shortcuts) as Array<keyof typeof shortcuts>).map((key) => (
                <label key={key}>
                  {shortcuts[key]}
                  <input
                    placeholder="Unassigned"
                    value={settings[key]}
                    onChange={(e) => change({ [key]: e.target.value })}
                  />
                </label>
              ))}
              <p>Use combinations like Ctrl+Alt+R. Clear a shortcut to disable it.</p>
            </>
          )}
          {tab === 'HUD' && (
            <>
              {toggle('Show HUD when minimized', 'hud')}
              {toggle('Expanded HUD', 'expanded')}
              {toggle('Exclude from screen capture', 'exclude')}
            </>
          )}
          {tab === 'File naming' && <Naming settings={settings} change={change} />}
        </section>
        <button className="plate primary save" onClick={submit}>
          <Check /> Save
        </button>
      </div>
    </section>
  );
}
