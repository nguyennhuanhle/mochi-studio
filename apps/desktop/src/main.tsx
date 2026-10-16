import React from "react";
import ReactDOM from "react-dom/client";
import { HashRouter, Route, Routes } from "react-router";
import "./i18n";
import "./styles.css";
import MainShell from "./components/MainShell";
import Countdown from "./routes/Countdown";
import Editor from "./routes/Editor";
import Home from "./routes/Home";
import Record from "./routes/Record";
import Recorded from "./routes/Recorded";
import RecorderBar from "./routes/RecorderBar";
import RegionPicker from "./routes/RegionPicker";
import Teleprompter from "./routes/Teleprompter";
import Draw from "./routes/Draw";
import Snip, { ScrollBar } from "./routes/Snip";
import Annotate from "./routes/Annotate";
import Guide, { StepsBar } from "./routes/Guide";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <HashRouter>
      <Routes>
        {/* Cửa sổ phụ khi quay (trong suốt, không có vỏ cửa sổ chính) */}
        <Route path="/recorder-bar" element={<RecorderBar />} />
        <Route path="/countdown" element={<Countdown />} />
        <Route path="/region-picker" element={<RegionPicker />} />
        <Route path="/teleprompter" element={<Teleprompter />} />
        <Route path="/draw" element={<Draw />} />
        <Route path="/snip" element={<Snip />} />
        <Route path="/scroll-bar" element={<ScrollBar />} />
        <Route path="/steps-bar" element={<StepsBar />} />
        {/* Cửa sổ chính */}
        <Route path="/" element={<MainShell><Home /></MainShell>} />
        <Route path="/record" element={<MainShell><Record /></MainShell>} />
        <Route path="/recorded" element={<MainShell><Recorded /></MainShell>} />
        <Route path="/editor" element={<MainShell><Editor /></MainShell>} />
        <Route path="/annotate" element={<MainShell><Annotate /></MainShell>} />
        <Route path="/guide" element={<MainShell><Guide /></MainShell>} />
      </Routes>
    </HashRouter>
  </React.StrictMode>,
);
