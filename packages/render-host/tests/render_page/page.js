// A test page for the render service: it first checks that nothing outside its own folder can be reached, then
// draws `input.frames` frames on a 2D canvas.
async function reached(url) {
  try {
    const response = await fetch(url);
    return response.ok;
  } catch (_) {
    return false;
  }
}

swoftyRender.register({
  async prepare(input) {
    if (document.visibilityState !== "visible") throw new Error("the page is " + document.visibilityState);
    if (window.devicePixelRatio !== 1) throw new Error("device pixel ratio " + window.devicePixelRatio);
    for (const url of [
      "http://example.com/",
      "https://example.com/",
      "http://127.0.0.1:9/",
      "http://localhost/",
      "/../secret.txt",
      "/%2e%2e/secret.txt",
      "/..%5csecret.txt",
      "file:///C:/Windows/win.ini",
    ]) {
      if (await reached(url)) throw new Error("reached " + url);
    }
    if (!(await reached("/page.js"))) throw new Error("its own folder is not served");
    this.canvas = document.createElement("canvas");
    this.canvas.width = 1920;
    this.canvas.height = 1080;
    return { frames: input.frames };
  },
  frame(i) {
    const c = this.canvas.getContext("2d");
    c.fillStyle = "rgb(" + ((i * 40) % 255) + ", 80, 160)";
    c.fillRect(0, 0, 1920, 1080);
    c.fillStyle = "#fff";
    c.font = "120px sans-serif";
    c.fillText("frame " + i, 200, 400);
    return new Promise((resolve, reject) =>
      this.canvas.toBlob((b) => (b ? resolve(b) : reject(new Error("no blob"))), "image/jpeg", 0.8),
    );
  },
});
