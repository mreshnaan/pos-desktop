const { app, BrowserWindow, ipcMain } = require("electron");
const path = require("node:path");

const DEV_URL = process.env.VITE_DEV_SERVER_URL;

function createWindow() {
  const win = new BrowserWindow({
    width: 1280,
    height: 800,
    webPreferences: {
      preload: path.join(__dirname, "preload.cjs"),
      contextIsolation: true,
      nodeIntegration: false,
    },
  });
  if (DEV_URL) win.loadURL(DEV_URL);
  else win.loadFile(path.join(__dirname, "..", "dist", "index.html"));
}

// Silent thermal printing: render receipt HTML in a hidden window, print silently.
ipcMain.handle("print-receipt", async (_e, html) => {
  const w = new BrowserWindow({ show: false, width: 320, height: 600 });
  try {
    await w.loadURL("data:text/html;charset=utf-8," + encodeURIComponent(html));
    await new Promise((resolve, reject) => {
      w.webContents.print({ silent: true, margins: { marginType: "none" } }, (ok, err) =>
        ok ? resolve() : reject(new Error(err || "print failed")),
      );
    });
  } finally {
    w.destroy();
  }
});

app.whenReady().then(createWindow);
app.on("window-all-closed", () => {
  if (process.platform !== "darwin") app.quit();
});
