import { mount } from "../shared/mount";
import { useView } from "../shared/useView";
import { Settings } from "./Settings";
import "./waiting.css";

function SettingsWindow() {
  const { view, error } = useView("settings");
  if (error) return <p role="alert">{error.message}</p>;
  return view && <Settings view={view} />;
}

mount(<SettingsWindow />);
