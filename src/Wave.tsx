import { memo } from 'react';
import { Mic, Monitor } from 'lucide-react';
import type { State } from './bridge';

type Levels = Pick<State, 'mode' | 'micLevel' | 'systemLevel' | 'source'>;

function Glass({ name, colors }: { name: string; colors: string[] }) {
  return (
    <linearGradient id={name} x2="0" y2="1">
      {colors.map((color, i) => (
        <stop key={i} offset={i / (colors.length - 1)} stopColor={color} />
      ))}
    </linearGradient>
  );
}

export function Wave({
  source,
  mode,
  micLevel,
  systemLevel,
  small = false,
}: Levels & { small?: boolean }) {
  const scale = (v: number) =>
    mode === 'idle' ? 1 : mode === 'paused' ? 0.02 : Math.min(1, 0.02 + Math.sqrt(v) * 1.6);
  return (
    <div aria-hidden="true" className={'wave ' + mode} key={source}>
      {!small && (
        <svg viewBox="0 0 900 230" preserveAspectRatio="none">
          {[50, 170].map((y) => (
            <path
              key={y}
              stroke="currentColor"
              opacity=".75"
              d={`M65 ${y}h770 M132 ${y - 5}v10m9 -10v10m9 -10v10 M370 ${y - 5}v10m9 -10v10 M572 ${y - 5}v10m9 -10v10 M701 ${y - 5}v10m9 -10v10m9 -10v10`}
            />
          ))}
          <path d="M0 117H900" stroke="#dfffff" />
        </svg>
      )}
      {source !== 'system' && (
        <div className="layer ice" style={{ transform: `scaleY(${scale(micLevel)})` }}>
          <Bars color="ice" both={source === 'both'} small={small} />
        </div>
      )}
      {source !== 'mic' && (
        <div className="layer fire" style={{ transform: `scaleY(${scale(systemLevel)})` }}>
          <Bars color="fire" both={source === 'both'} small={small} />
        </div>
      )}
    </div>
  );
}

// Keep the glass artwork static. Only the two composited layers follow audio levels.
const Bars = memo(function Bars({
  color,
  both,
  small,
}: {
  color: 'ice' | 'fire';
  both: boolean;
  small: boolean;
}) {
  const count = small ? 39 : 111;
  const width = 880 / count;
  return (
    <svg viewBox="0 0 900 230" preserveAspectRatio="none">
      <defs>
        <Glass
          name={color}
          colors={
            color === 'ice'
              ? ['#fff', '#00ffff', '#009bff', '#002856', '#0064cb', '#00f5ff', '#fff']
              : ['#fff', '#ffec67', '#ff8600', '#ff4000', '#ff7400', '#fff590', '#fff']
          }
        />
        <linearGradient id={color + '-glint'}>
          <stop stopColor="#fff" />
          <stop offset=".22" stopColor="#fff" stopOpacity=".35" />
          <stop offset=".5" stopColor="#fff" stopOpacity="0" />
          <stop offset=".9" stopColor="#01275f" stopOpacity=".4" />
          <stop offset="1" stopColor="#fff" />
        </linearGradient>
      </defs>
      {Array.from({ length: count }, (_, i) => {
        const x = (i + 0.5) * width + 10;
        const p = x / 450 - 1;
        const taper = 1 - Math.abs(p) ** 1.7;
        const peak = (offset: number, spread: number) => Math.exp(-(((p - offset) / spread) ** 2));

        const mic = both
          ? 15 +
            83 * peak(0.07, 0.11) +
            62 * peak(-0.35, 0.085) +
            46 * peak(0.4, 0.08) +
            23 * peak(-0.6, 0.085) +
            27 * peak(0.65, 0.08) +
            12 * Math.cos(46 * p) ** 2
          : 104 * peak(0, 0.12) + 28 * peak(0.23, 0.1) + 28 * peak(-0.23, 0.1) + 4;
        const system = both
          ? 7 + 22 * peak(0.23, 0.07) + 14 * peak(-0.36, 0.09) + 11 * Math.cos(14 * p) ** 2
          : 10 + 56 * Math.cos(7.5 * p + 1.57) ** 2;
        const h = 1 + (color === 'ice' ? mic : system) * taper;
        const center =
          color === 'ice'
            ? 117
            : 117 + (both ? (20 * Math.sin(17 * p) - 9 * Math.cos(25 * p)) * taper : -h * 0.4);
        const rect = { width: width * 0.76, height: 2 * h, y: center - h, rx: width * 0.37 };
        return (
          <g key={i} transform={`translate(${x - width * 0.38} 0)`}>
            <rect {...rect} fill={`url(#${color})`} />
            <rect {...rect} fill={`url(#${color}-glint)`} />
            {color === 'fire' && both && (
              <rect x={-1} y={center - 1} height={2.2} width={width + 1} fill="#fff5bb" />
            )}
          </g>
        );
      })}
    </svg>
  );
});

export function Meters({ source, mode, micLevel, systemLevel }: Levels) {
  return (
    <div className="meters">
      {(
        [
          ['mic', 'Mic', Mic, micLevel],
          ['system', 'System', Monitor, systemLevel],
        ] as const
      )
        .filter(([key]) => source === 'both' || key === source)
        .map(([key, name, Icon, value]) => {
          const level = mode === 'paused' ? 0 : Math.min(100, value * 100);
          return (
            <div className={key} key={key}>
              <Icon />
              {name}
              <div role="meter" aria-label={name} aria-valuenow={Math.round(level)}>
                <div>
                  <div style={{ transform: `scaleX(${level / 100})` }} />
                </div>
              </div>
            </div>
          );
        })}
    </div>
  );
}
