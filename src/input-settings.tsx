import type { ReactNode } from "react";
import { ArrowRight, Check, ChevronDown } from "lucide-react";
import * as Select from "@radix-ui/react-select";
import * as Slider from "@radix-ui/react-slider";
type Props = {
  sensitivity: number;
  busy: boolean;
  active: boolean;
  keymap: string;
  speed: (n: number) => void;
  setKeymap: (v: string) => void;
  hotkeys: ReactNode;
};
export function InputSettings({
  sensitivity,
  busy,
  active,
  keymap,
  speed,
  setKeymap,
  hotkeys,
}: Props) {
  return (
    <div className="stack">
      <h3>鼠标与键盘</h3>
      <div className="box">
        <div className="line row">
          <div className="fill">
            <strong>跨屏鼠标灵敏度</strong>
            <small>控制对端时的指针速度 · 默认 100%</small>
          </div>
          <div className="row wrap">
            <Slider.Root
              className="speed-slider"
              min={25}
              max={300}
              step={5}
              value={[sensitivity]}
              disabled={busy}
              onValueChange={([value]) => speed(value)}
            >
              <Slider.Track className="speed-track">
                <Slider.Range />
              </Slider.Track>
              <Slider.Thumb
                aria-label="跨屏鼠标灵敏度"
                aria-valuetext={sensitivity + "%"}
                className="speed-thumb"
              />
            </Slider.Root>
            <output>
              <b>{sensitivity}%</b>
            </output>
            <button
              className="plain link"
              disabled={busy}
              onClick={() => speed(100)}
            >
              恢复默认
            </button>
          </div>
        </div>
        <div className="line row between">
          <span className="fill">
            <strong>修饰键映射</strong>
            <small>{active ? "停止共享后可修改" : "连接前可选择预设"}</small>
          </span>
          <Select.Root
            disabled={active || busy}
            value={keymap}
            onValueChange={setKeymap}
          >
            <Select.Trigger className="preset-trigger" aria-label="映射预设">
              <Select.Value />
              <Select.Icon asChild>
                <ChevronDown />
              </Select.Icon>
            </Select.Trigger>
            <Select.Portal>
              <Select.Content
                className="preset-menu"
                position="popper"
                sideOffset={5}
                collisionPadding={8}
              >
                <Select.Viewport>
                  {[
                    ["k3", "K3 Pro"],
                    ["shortcut", "快捷键"],
                    ["physical", "原键位"],
                  ].map(([id, name]) => (
                    <Select.Item key={id} value={id} className="preset-item">
                      <Select.ItemText>{name}</Select.ItemText>
                      <Select.ItemIndicator>
                        <Check />
                      </Select.ItemIndicator>
                    </Select.Item>
                  ))}
                </Select.Viewport>
              </Select.Content>
            </Select.Portal>
          </Select.Root>
        </div>
        <div className="line row between">
          <span className="fill">
            <strong>macOS → Windows</strong>
            <small>双向对应 · 键位只读</small>
          </span>
          <div className="stack">
            {[
              "Command",
              keymap === "k3" ? "左 Option" : "Option",
              "Control",
            ].map((k, i) => (
              <span key={k} className="row between">
                <kbd>{k}</kbd>
                <ArrowRight />
                <kbd>
                  {
                    (keymap === "k3"
                      ? ["Alt", "Win", "Ctrl"]
                      : keymap === "shortcut"
                        ? ["Ctrl", "Alt", "Win"]
                        : ["Win", "Alt", "Ctrl"])[i]
                  }
                </kbd>
              </span>
            ))}
          </div>
        </div>
        <div className="line row">
          <div className="fill">
            <strong>紧急收回</strong>
            <small>Mac 也可使用 Fn + Esc</small>
          </div>
          {hotkeys}
        </div>
      </div>
    </div>
  );
}
