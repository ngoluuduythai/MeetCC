class MeetccPcmProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    this._pending = [];
    this._stopped = false;
    this.port.onmessage = (event) => {
      if (event.data?.type === "stop") {
        this._stopped = true;
      }
    };
  }

  process(inputs) {
    if (this._stopped) {
      return false;
    }
    const input = inputs[0]?.[0];
    if (!input) {
      return true;
    }
    const ratio = sampleRate / 16000;
    for (let i = 0; i < input.length; i += ratio) {
      const index = Math.floor(i);
      this._pending.push(input[index] || 0);
    }
    const chunk = 5120; // 320 ms at 16 kHz
    while (this._pending.length >= chunk) {
      const frame = this._pending.splice(0, chunk);
      const buffer = new ArrayBuffer(frame.length * 4);
      const view = new DataView(buffer);
      for (let i = 0; i < frame.length; i += 1) {
        view.setFloat32(i * 4, frame[i], true);
      }
      this.port.postMessage(buffer, [buffer]);
    }
    return true;
  }
}

registerProcessor("meetcc-pcm", MeetccPcmProcessor);
