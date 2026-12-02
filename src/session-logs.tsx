import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { Button } from "./ui/button";

type Entry = { utc_ms: number; pid: number; event: string; detail: string };
const labels: Record<string, string> = {launch:"启动", start:"连接", handshake:"握手", phase:"状态", health:"心跳", reader_exit:"读取结束", end:"结束"};
export function SessionLogs({openFolder}: {openFolder:()=>void}) {
  const [entries,setEntries] = useState<Entry[]>([]);
  const [error,setError] = useState("");
  const viewport = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  useEffect(()=>{
    if (!isTauri()) return;
    let closed=false;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      try {
        const rows=await invoke<Entry[]>("recent_logs");
        if (!closed) {setEntries(rows);setError("");}
      } catch(e) {if(!closed)setError(String(e));}
      if(!closed)timer=setTimeout(refresh,1500);
    }
    void refresh();
    return ()=>{closed=true;clearTimeout(timer);};
  },[]);
  useLayoutEffect(()=>{
    const el=viewport.current;
    if(el && follow.current)el.scrollTop=el.scrollHeight;
  },[entries]);
  return <section className="session-logs">
    <header><h2>本机日志</h2>{isTauri() && <Button variant="outline" onClick={openFolder}>打开日志目录</Button>}</header>
    {error && <p role="alert">{error}</p>}
    <div className="log-viewport" ref={viewport} tabIndex={0} aria-label="最近 200 条本机日志" onScroll={e=>{const el=e.currentTarget;follow.current=el.scrollHeight-el.clientHeight-el.scrollTop<12;}}>
      {entries.map((row,i)=><div className="log-row" key={row.utc_ms+"-"+row.pid+"-"+i}>
        <time title={new Date(row.utc_ms).toLocaleString()}>{new Date(row.utc_ms).toLocaleTimeString("zh-CN",{hour12:false})}</time>
        <span>{labels[row.event] || row.event}</span><div>{row.detail}</div>
      </div>)}
      {!entries.length && !error && <p>{isTauri()?"暂无日志":"日志在桌面应用中显示"}</p>}
    </div>
  </section>;
}
