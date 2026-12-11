// Sound effects, generated with the Web Audio API (no audio files, works offline).
// Installed once when the window opens; the Rust side calls window.sfx('name').
window.sfx = (function () {
  let ctx = null;
  let flip = false;

  function tone(freq, start, length, type, volume, slideTo) {
    const t = ctx.currentTime + start;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = type || 'square';
    osc.frequency.setValueAtTime(freq, t);
    if (slideTo) osc.frequency.exponentialRampToValueAtTime(slideTo, t + length);
    gain.gain.setValueAtTime(volume || 0.08, t);
    gain.gain.exponentialRampToValueAtTime(0.0001, t + length);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(t);
    osc.stop(t + length + 0.02);
  }

  const notes = (list, gap, len, type, vol) => list.forEach((f, i) => tone(f, i * gap, len, type, vol));

  const sounds = {
    chomp:  () => { flip = !flip; tone(flip ? 520 : 390, 0, 0.06, 'square', 0.04); },
    star:   () => notes([523, 659, 784, 1047], 0.07, 0.12, 'triangle', 0.09),
    cherry: () => { tone(880, 0, 0.08, 'sine', 0.1); tone(1320, 0.08, 0.14, 'sine', 0.1); },
    combo:  () => { tone(660, 0, 0.06, 'square', 0.05); tone(990, 0.06, 0.1, 'square', 0.05); },
    appear: () => tone(600, 0, 0.18, 'sine', 0.08, 1500),
    exit:   () => notes([392, 523, 659, 784], 0.1, 0.18, 'triangle', 0.1),
    hit:    () => tone(320, 0, 0.5, 'sawtooth', 0.09, 60),
    eat:    () => tone(180, 0, 0.3, 'square', 0.07, 1400),
    clear:  () => notes([523, 659, 784, 659, 784, 1047], 0.11, 0.16, 'triangle', 0.1),
    over:   () => notes([392, 330, 262, 196], 0.18, 0.26, 'sawtooth', 0.07),
    tick:   () => tone(1100, 0, 0.05, 'square', 0.04),
  };

  return function (name) {
    try {
      ctx = ctx || new (window.AudioContext || window.webkitAudioContext)();
      if (ctx.state === 'suspended') ctx.resume();
      (sounds[name] || function () {})();
    } catch (e) { /* no audio device: stay silent */ }
  };
})();
