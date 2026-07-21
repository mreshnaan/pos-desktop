import "dotenv/config";
import { loadConfig } from "./config";
import { createApp } from "./app";

const config = loadConfig();
const app = createApp();

app.listen(config.port, () => {
  console.log(`NovaPOS API listening on :${config.port} (${config.nodeEnv})`);
});
