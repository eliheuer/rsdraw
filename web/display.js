// The DOM input target and the Rust document survive a GPU device or context loss.
const labels = { webgpu: 'WebGPU', webgl2: 'WebGL2', cpu: 'CPU' };

export class Display {
  constructor(board, app, GpuPresenter, redraw, fail) {
    this.board = board;
    this.app = app;
    this.GpuPresenter = GpuPresenter;
    this.redraw = redraw;
    this.fail = fail;
    this.generation = 0;
    this.backend = null;
    window.addEventListener('rsdraw-device-lost', event => {
      if (event.detail === this.generation) this.recover('WebGPU device lost');
    });
  }

  async open(first = 'webgpu') {
    const choices = ['webgpu', 'webgl2', 'cpu'];
    if (!choices.includes(first)) throw new Error('Unknown renderer: ' + first);
    this.switching = true;
    this.backend = null;
    this.generation++;
    this.presenter?.free();
    this.presenter = null;
    for (const choice of choices.slice(choices.indexOf(first))) {
      if (choice === 'webgpu' && !navigator.gpu) continue;
      const next = document.createElement('canvas');
      next.setAttribute('aria-hidden', 'true');
      const generation = ++this.generation;
      try {
        if (choice === 'cpu') {
          if (!next.getContext('2d')) throw new Error('Canvas 2D is unavailable');
        } else {
          this.presenter = await this.GpuPresenter.open(next, choice, generation);
        }
      } catch (error) {
        if (choice === 'cpu') throw error;
        console.warn(choice + ' renderer unavailable', error);
        continue;
      }
      next.addEventListener('webglcontextlost', event => {
        event.preventDefault();
        if (generation === this.generation) this.recover('WebGL context lost');
      });
      this.canvas?.remove();
      this.canvas = next;
      this.board.prepend(next);
      this.backend = choice;
      this.switching = false;
      document.getElementById('renderer').textContent = labels[choice];
      this.resize();
      this.redraw();
      return;
    }
  }

  resize() {
    const rect = this.board.getBoundingClientRect();
    // Keep the desktop tool strip accessible on narrow touch screens.
    this.uiScale = Math.min(1, rect.width / 620, rect.height / 455) || 1;
    const width = Math.max(1, rect.width / this.uiScale);
    const height = Math.max(1, rect.height / this.uiScale);
    this.app.resize(width, height);
    if (!this.canvas) return;
    const limit = this.presenter?.maxDimension ?? 8192;
    this.scale = Math.min((devicePixelRatio || 1) * this.uiScale, limit / width, limit / height,
      Math.sqrt(12000000 / (width * height)));
    const pixelsX = Math.max(1, Math.round(width * this.scale));
    const pixelsY = Math.max(1, Math.round(height * this.scale));
    if (this.canvas.width !== pixelsX) this.canvas.width = pixelsX;
    if (this.canvas.height !== pixelsY) this.canvas.height = pixelsY;
  }

  paint() {
    if (this.switching || !this.backend) return;
    try {
      if (this.presenter) this.presenter.paint(this.app, this.canvas.width, this.canvas.height, this.scale);
      else this.app.paintCpu(this.canvas, this.scale);
    } catch (error) {
      this.recover(error);
    }
  }

  recover(reason) {
    if (this.switching) return;
    if (this.backend === 'cpu') return this.fail(reason);
    console.warn('Switching rsdraw renderer:', reason);
    this.open(this.backend === 'webgpu' ? 'webgl2' : 'cpu').catch(this.fail);
  }
}
