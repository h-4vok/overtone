import { X } from 'lucide-react';
import type { Field, State } from './bridge';

type Values = Record<string, string>;

export default function Fields({
  schema,
  values,
  suggestions,
  edit,
  required,
}: {
  schema: Field[];
  values: Values;
  suggestions: State['suggestions'];
  edit: (fields: Values) => void;
  required?: boolean;
}) {
  return (
    <div className="fields">
      {schema.map(({ key, type, label, options, required: mandatory }) => {
        const list = type === 'list';
        const value = values[key] ?? '';
        const parts = list ? value.split(',') : [value];
        const last = (parts.pop() ?? '').trimStart();
        const chips = parts.map((p) => p.trim()).filter(Boolean);
        const change = (v: string) => edit({ ...values, [key]: v });
        const update = (text: string) => change([...chips, text].join(', '));
        return (
          <div className="field" key={key}>
            <label htmlFor={key} title={label}>
              {label}
              {required && mandatory && <em> *</em>}
            </label>
            <div className="box">
              {type === 'select' ? (
                <select
                  aria-label={label}
                  id={key}
                  value={value}
                  onChange={(e) => change(e.target.value)}
                >
                  <option value="">Choose…</option>
                  {options.map((o) => (
                    <option key={o}>{o}</option>
                  ))}
                </select>
              ) : (
                <div className="tags">
                  {chips.map((chip, i) => (
                    <button
                      key={i}
                      type="button"
                      aria-label={'Remove ' + chip}
                      onClick={() => change([...chips.filter((_, j) => i !== j), last].join(', '))}
                    >
                      {chip}
                      <X />
                    </button>
                  ))}
                  <input
                    id={key}
                    value={last}
                    autoComplete="off"
                    list={'suggest-' + key}
                    onChange={(e) => update(e.target.value)}
                    onBlur={() => {
                      if (list && last) update(last + ', ');
                    }}
                    onKeyDown={(e) => {
                      if (list && e.key === 'Enter' && last) {
                        e.preventDefault();
                        update(last + ', ');
                      }
                      if (e.key === 'Backspace' && !last && chips.length) change(chips.join(', '));
                    }}
                  />
                  <datalist id={'suggest-' + key}>
                    {suggestions[key]
                      ?.filter((o) => !chips.includes(o))
                      .map((o) => (
                        <option value={o} key={o} />
                      ))}
                  </datalist>
                </div>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}
