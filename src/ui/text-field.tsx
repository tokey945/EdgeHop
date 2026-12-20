import { useRef, type ComponentPropsWithoutRef } from "react";
import { Search, Network, X } from "lucide-react";

type Props = Omit<
  ComponentPropsWithoutRef<"input">,
  "value" | "onChange" | "type"
> & {
  kind: "search" | "address";
  value: string;
  onValueChange: (value: string) => void;
};

export function TextField({ kind, value, onValueChange, ...props }: Props) {
  const input = useRef<HTMLInputElement>(null);
  const search = kind === "search";
  const Icon = search ? Search : Network;
  return (
    <div
      className={`text-field field-${kind}`}
      data-invalid={props["aria-invalid"]}
    >
      <Icon aria-hidden />
      <input
        {...props}
        ref={input}
        type={search ? "search" : "text"}
        value={value}
        onChange={(e) => onValueChange(e.target.value)}
      />
      {value && !props.disabled && (
        <button
          type="button"
          aria-label={search ? "清空搜索" : "清空地址"}
          onClick={() => {
            onValueChange("");
            input.current?.focus();
          }}
        >
          <X aria-hidden />
        </button>
      )}
    </div>
  );
}
