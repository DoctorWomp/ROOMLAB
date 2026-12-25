import React from "react";
import ReactDOM from "react-dom/client";
import App from "./app";
import "./styles/app.css";

// A file dropped where nothing takes it would otherwise replace the whole app with that file.
for (const e of ["dragover", "drop"]) window.addEventListener(e, (x) => x.preventDefault());

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
