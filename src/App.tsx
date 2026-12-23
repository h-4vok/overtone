import { memo, useCallback, useEffect, useRef, useState } from 'react';
import {
  CheckCircle2,
  ChevronDown,
  Circle,
  Folder,
  GripVertical,
  Layers,
  Maximize,
  Mic,
  Minus,
  Monitor,
  ChevronUp,
  Pause,
  Play,
  Settings,
  Square,
  X,
} from 'lucide-react';
import { call, isHud, type State } from './bridge';
import { createCues } from './cues';
import './ambience.css';
import Fields from './Fields';
import SettingsView, { sources } from './SettingsView';
import { Meters, Wave } from './Wave';

function Logo() {
  return (
    <strong className="logo">
      <svg aria-hidden="true" viewBox="0 0 88 52">
        <path
          fill="#ff7900"
          d="M0 33l4-5h16L34 10v21L53 0v32l11-14 4 10h20l-4 5H65l-2-5-15 20V18L29 52V23l-7 10z"
        />
      </svg>
      Overtone
    </strong>
  );
}

function clock(seconds: number) {
  return [seconds / 3600, (seconds / 60) % 60, seconds % 60]
    .map((t) => String(Math.floor(t)).padStart(2, '0'))
    .join(':');
}

type Run = (action: string, args?: Record<string, unknown>) => void;
const Visual = memo(Wave);

function Recorder({ data, run }: { data: State; run: Run }) {
  const {
    mode,
    seconds,
    fields,
    settings: { expanded },
    source,
    micLevel,
    systemLevel,
  } = data;
  const paused = mode === 'paused';
  const action = paused ? 'Resume' : 'Pause';
  const levels = { source, mode, micLevel, systemLevel };
  const timer = (
    <time>
      {isHud && <i />}
      {clock(seconds)}
    </time>
  );
  const controls = (
    <div className="controls">
      {!isHud && (
        <button className="plate shrink" aria-label="Minimize to HUD" onClick={() => run('hud')}>
          <Maximize />
        </button>
      )}
      <button className="plate" aria-label={action} onClick={() => run(action.toLowerCase())}>
        {paused ? <Play /> : <Pause />}
        {!isHud && action}
      </button>
      <button className="plate stop" aria-label="Stop" onClick={() => run('stop')}>
        <Square />
        {!isHud && 'Stop'}
      </button>
    </div>
  );
  if (isHud)
    return (
      <section className={`hud ${mode} ${expanded ? 'expanded' : 'compact'}`}>
        <div className="grip" data-tauri-drag-region>
          <GripVertical />
        </div>
        <button className="plate restore" title="Restore main window" onClick={() => run('show')}>
          <Maximize aria-hidden="true" /> Restore
        </button>
        {expanded && <b>{fields.title || 'Untitled'}</b>}
        {timer}
        <Visual {...levels} small />
        {expanded && <Meters {...levels} />}
        {controls}
        <button
          className="plate expand"
          title={expanded ? 'Collapse HUD' : 'Expand HUD'}
          aria-label={expanded ? 'Collapse' : 'Expand'}
          onClick={() => run('expand')}
        >
          {expanded ? <ChevronDown /> : <ChevronUp />}
        </button>
      </section>
    );
  return (
    <section className={'active ' + mode}>
      {timer}
      <div className="badge">
        <i />
        {mode}
      </div>
      <Visual {...levels} />
      <Meters {...levels} />
      <Fields
        schema={data.settings.fields}
        suggestions={data.suggestions}
        values={fields}
        edit={(fields) => run('update', { fields })}
      />
      {controls}
    </section>
  );
}

function Menu({ data, run }: { data: State; run: Run }) {
  const { settings, fields, source, suggestions } = data;
  return (
    <section className="menu">
      <Visual source={source} micLevel={0} systemLevel={0} mode="idle" />
      <div className="sources">
        {Object.entries(sources).map(([key, name], i) => {
          const Icon = [Mic, Monitor, Layers][i];
          return (
            <button
              key={key}
              className="plate"
              aria-pressed={source === key}
              onClick={() => run('update', { source: key, fields })}
            >
              <Icon />
              {name}
            </button>
          );
        })}
      </div>
      <Fields
        schema={settings.fields}
        suggestions={suggestions}
        values={fields}
        edit={(fields) => run('update', { fields })}
      />
      <div className="cta">
        <button className="plate primary" onClick={() => run('start', { fields, source })}>
          <Circle />
          Start recording
        </button>
      </div>
      {settings.shortcut && (
        <div className="shortcut">
          {settings.shortcut.split('+').map((key) => (
            <kbd key={key}>{key}</kbd>
          ))}
        </div>
      )}
      <button className="location" onClick={() => run('openFolder')}>
        <Folder />
        <span>{settings.folder}</span>
      </button>
    </section>
  );
}

function Pending({
  item,
  suggestions,
  run,
  later,
}: {
  item: State['pending'][number];
  suggestions: State['suggestions'];
  run: Run;
  later: () => void;
}) {
  const [fields, setFields] = useState(item.fields);
  return (
    <section className="pending panel">
      <h1>
        <CheckCircle2 /> Recording saved
      </h1>
      <p>Complete the required fields to finish naming your file.</p>
      <time>{clock(item.seconds)}</time>
      <Fields
        schema={item.settings.fields}
        suggestions={suggestions}
        values={fields}
        edit={setFields}
        required
      />
      <div className="actions">
        <button className="plate primary" onClick={() => run('finish', { id: item.id, fields })}>
          Finish
        </button>
        <button className="plate" onClick={later}>
          Later
        </button>
      </div>
    </section>
  );
}

export default function App() {
  const [state, setState] = useState<State>();
  const [cues] = useState(createCues);
  const previous = useRef<State | undefined>(undefined);
  const [error, setError] = useState('');
  const [settings, configure] = useState(false);
  const [pendingId, setPending] = useState('');
  const [dismissed, dismiss] = useState('');
  const [saved, setSaved] = useState(false);
  const fail = useCallback((e: unknown) => setError(String(e)), []);
  const sequence = useRef(0);
  const busy = useRef(false);
  const run = useCallback(
    async (action: string, args?: Record<string, unknown>) => {
      if (busy.current && action === 'status') return;
      const id = ++sequence.current;
      busy.current = true;
      if (action === 'start') cues.beforeCapture();
      if (action !== 'status') setError('');
      if (action === 'update') setState((s) => s && { ...s, ...args });
      try {
        const generation = cues.generation();
        const data = await call(action, args);
        if (sequence.current !== id) return;
        const last = previous.current;
        previous.current = data;
        if (last?.warning !== data.warning) dismiss('');
        setState(data);
        if (data.mode === 'idle') cues.idle(generation);
        if (!data.settings.sounds || data.mode !== 'idle') cues.silence();
        else if (action === 'save') cues.play('confirm');
        if (action === 'save' || data.mode !== 'idle') configure(false);
        if (data.mode !== 'idle') {
          setPending('');
          setSaved(false);
        } else if (
          last &&
          (last.mode !== 'idle' ||
            (data.path && data.path !== last.path) ||
            data.pending.length > last.pending.length ||
            action === 'finish')
        ) {
          const pending = data.pending.find((p) => !last.pending.some((item) => item.id === p.id));
          setPending(pending?.id || '');
          setSaved(!pending && !!data.path);
          if (!pending && data.path && data.settings.sounds && !isHud) cues.play('confirm');
        }
      } catch (e) {
        fail(e);
      } finally {
        if (sequence.current === id) busy.current = false;
      }
    },
    [cues, fail],
  );
  useEffect(() => {
    window.addEventListener('overtone-before-capture', cues.beforeCapture);
    void run('status');
    const poll = () => {
      if (!document.hidden) void run('status');
      timer = setTimeout(poll, previous.current?.mode === 'recording' ? 33 : 100);
    };
    let timer = setTimeout(poll, 100);
    return () => {
      window.removeEventListener('overtone-before-capture', cues.beforeCapture);
      cues.silence();
      clearTimeout(timer);
    };
  }, [cues, run]);
  useEffect(() => {
    if (!saved || isHud) return;
    const timer = setTimeout(() => {
      setSaved(false);
      void run('hide');
    }, 3500);
    return () => clearTimeout(timer);
  }, [saved, run]);
  if (!state) return <main className="loading">{error || <Logo />}</main>;
  const { mode, settings: cfg, pending, warning } = state;
  const item = pending.find((p) => p.id === pendingId);
  const active = mode !== 'idle';
  const sounds = !active && cfg.sounds && !isHud;
  const theme =
    cfg.theme === 'system'
      ? window.matchMedia('(prefers-color-scheme:dark)').matches
        ? 'dark'
        : 'light'
      : cfg.theme;
  return (
    <main
      onPointerOver={(e) => {
        if (!sounds) return;
        const button = (e.target as Element).closest('button:enabled');
        if (button && !(e.relatedTarget instanceof Node && button.contains(e.relatedTarget)))
          cues.play('hover');
      }}
      onClickCapture={(e) => {
        if (!sounds) return;
        const button = (e.target as Element).closest('button');
        if (!button || button.closest('.cta,.save,.pending .primary')) return;
        cues.play(button.closest('nav,.window') ? 'settings' : 'select');
      }}
      className={
        isHud
          ? 'floating'
          : `${theme} ${active ? 'live' : settings ? 'config' : item || saved ? 'result' : 'home'}`
      }
    >
      {!isHud && (
        <>
          <div className="scene" />
          <header data-tauri-drag-region>
            <Logo />
            <div className="window">
              {!active && !saved && !item && (
                <button
                  aria-label={settings ? 'Back' : 'Settings'}
                  aria-pressed={settings}
                  onClick={() => {
                    configure(!settings);
                    setError('');
                  }}
                >
                  <Settings />
                </button>
              )}
              <button aria-label="Minimize" onClick={() => run('hide')}>
                <Minus />
              </button>
              <button aria-label="Close" onClick={() => run('hide')}>
                <X />
              </button>
            </div>
          </header>
        </>
      )}
      {active ? (
        <Recorder data={state} run={run} />
      ) : (
        !isHud &&
        (settings ? (
          <SettingsView initial={cfg} save={(settings) => run('save', { settings })} fail={fail} />
        ) : item ? (
          <Pending
            key={item.id}
            item={item}
            suggestions={state.suggestions}
            run={run}
            later={() => {
              setPending('');
              setError('');
              dismiss(warning);
            }}
          />
        ) : saved ? (
          <section className="panel success">
            <h1>
              <CheckCircle2 /> Recording saved
            </h1>
            <p>{state.path}</p>
            <p>{(state.bytes / 1048576).toFixed(2)} MB</p>
            <div className="actions">
              <button
                className="plate primary"
                onClick={() => {
                  setSaved(false);
                  void run('openFolder', { last: true });
                }}
              >
                <Folder />
                Open folder
              </button>
              <button className="plate" onClick={() => setSaved(false)}>
                Done
              </button>
            </div>
          </section>
        ) : (
          <>
            <Menu data={state} run={run} />
            {pending.length > 1 ? (
              <select
                className="backlog"
                aria-label="Pending recordings"
                value=""
                onChange={(e) => setPending(e.target.value)}
              >
                <option value="" disabled>
                  {pending.length} pending
                </option>
                {pending.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.stamp} · {p.fields.title || 'Untitled'} · {clock(p.seconds)}
                  </option>
                ))}
              </select>
            ) : (
              pending.length > 0 && (
                <button className="plate backlog" onClick={() => setPending(pending[0].id)}>
                  {pending.length} pending
                </button>
              )
            )}
          </>
        ))
      )}
      {(error || (warning && warning !== dismissed)) && (
        <button
          className="alert"
          role="alert"
          onClick={() => {
            setError('');
            dismiss(warning);
          }}
        >
          {error || warning}
        </button>
      )}
    </main>
  );
}
