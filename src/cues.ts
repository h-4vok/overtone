// Each motif shares the same D-major palette. Keep hover much shorter and quieter.
const notes = {
  hover: [1175],
  select: [587, 880],
  settings: [440, 659, 988],
  confirm: [587, 740, 880, 1175],
};

export function createCues() {
  let audio: AudioContext | undefined;
  let generation = 0;
  let blocked = false;
  let nextHover = 0;

  function silence() {
    if (audio) {
      void audio.close();
      audio = undefined;
    }
  }

  function beforeCapture() {
    // Ignore idle replies that were already in flight when capture began.
    generation++;
    blocked = true;
    silence();
  }

  function play(name: keyof typeof notes) {
    const hover = name === 'hover';
    const now = performance.now();
    if (blocked || (hover && now < nextHover)) return;
    nextHover = now + 90;
    try {
      audio ??= new AudioContext({ latencyHint: 'interactive' });
      const ctx = audio;
      // Do not queue hover notes while WebView2 is waiting for a user gesture.
      if (ctx.state === 'suspended') {
        void ctx.resume();
        return;
      }
      const duration = hover ? 0.055 : name === 'confirm' ? 0.26 : 0.105;
      notes[name].forEach((hz, i) => {
        const at = ctx.currentTime + i * (name === 'confirm' ? 0.065 : 0.034);
        const voice = ctx.createOscillator();
        const amp = ctx.createGain();
        voice.type = i === 0 && !hover ? 'triangle' : 'sine';
        voice.frequency.setValueAtTime(hz * 0.94, at);
        voice.frequency.exponentialRampToValueAtTime(hz, at + 0.012);
        amp.gain.setValueAtTime(0.0001, at);
        amp.gain.exponentialRampToValueAtTime(hover ? 0.015 : 0.038, at + 0.005);
        amp.gain.exponentialRampToValueAtTime(0.0001, at + duration);
        voice.connect(amp).connect(ctx.destination);
        voice.start(at);
        voice.stop(at + duration);
      });
    } catch {
      // An unavailable output device must never prevent recording.
      silence();
    }
  }
  return {
    play,
    silence,
    beforeCapture,
    generation: () => generation,
    idle: (requestGeneration: number) => {
      if (requestGeneration === generation) blocked = false;
    },
  };
}
