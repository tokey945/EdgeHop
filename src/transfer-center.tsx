import { useEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { ArrowDownToLine, ArrowUpFromLine, Clipboard, FileUp, Layers, X } from "lucide-react";

type Transfer = { id: number; incoming: boolean; name: string; total: number; done: number; state: string; can_reveal: boolean };
type Snapshot = { enabled: boolean; clipboard: string; items: Transfer[] };
const bytes = (n: number) => n < 1024 ? n + " B" : n < 1048576 ? (n / 1024).toFixed(1) + " KiB" : (n / 1048576).toFixed(1) + " MiB";
const wait = () => new Promise(resolve => setTimeout(resolve, 200));

export function TransferCenter({connected, visible, peer}: {connected:boolean; visible:boolean; peer:string}) {
  const [view,setView] = useState<Snapshot>({enabled:true,clipboard:"",items:[]});
  const [error,setError] = useState("");
  const [busy,setBusy] = useState(false);
  const [pending,setPending] = useState<string[]>([]);
  const [drag,setDrag] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const running = useRef(false);
  const current = useRef<number | null>(null);
  useEffect(() => {
    let closed=false;
    let timer:ReturnType<typeof setTimeout>;
    async function refresh(){
      try { const next=await invoke<Snapshot>("share_status"); if(!closed)setView(next); }
      catch(e){if(!closed)setError(String(e))}
      finally{if(!closed)timer=setTimeout(refresh,400)}
    }
    if(visible && isTauri())void refresh();
    return ()=>{closed=true;clearTimeout(timer)};
  },[visible]);
  async function send(files: File[]){
    if(!connected || running.current || !files.length)return;
    running.current=true;setBusy(true);setError("");
    try {
      for(let i=0;i<files.length;i++){
        setPending(files.slice(i+1).map(f=>f.name));
        const file=files[i];
        const id=await invoke<number>("file_start",{name:file.name,total:file.size});
        current.current=id;
        for(let offset=0;offset<file.size;offset+=32768){
          const data=new Uint8Array(await file.slice(offset,offset+32768).arrayBuffer());
          await invoke("file_chunk",{id,data:btoa(String.fromCharCode(...data))});
        }
        await invoke("file_end",{id});
        for(;;){
          const snapshot=await invoke<Snapshot>("share_status");
          const row=snapshot.items.find(r=>r.id===id && !r.incoming);
          if(row?.state==="对端已保存")break;
          if(row?.state!=="等待接收确认")throw new Error(row?.state || "文件任务已结束");
          await wait();
        }
        current.current=null;
      }
    }catch(e){
      if(current.current!==null)await invoke("file_abort",{id:current.current}).catch(()=>{});
      setError(String(e));
    }finally{current.current=null;running.current=false;setBusy(false);setPending([])}
  }
  async function toggle(){
    if(!isTauri()){setView(v=>({...v,enabled:!v.enabled}));return;}
    try{await invoke("clipboard_sync",{enabled:!view.enabled});setView(await invoke<Snapshot>("share_status"))}catch(e){setError(String(e))}
  }
  if(!visible)return null;
  return <section className="transfer-center">
    <p>{connected ? "已配对 · "+peer : "连接设备并完成配对后，即可双向传输。"}</p>
    <div className="transfer-tools">
      <div className="clipboard-setting">
        <label className="clip-switch"><span><Clipboard size={17}/>跨屏时同步剪贴板</span><input type="checkbox" role="switch" title="跨屏时同步文字和图片" checked={view.enabled} onChange={toggle}/></label>
        {connected && view.enabled && view.clipboard && <small role="status">{view.clipboard}</small>}
      </div>
      <button className="file-drop" data-over={drag} disabled={!connected || busy}
        onDragOver={e=>{e.preventDefault();setDrag(true)}} onDragLeave={()=>setDrag(false)}
        onDrop={e=>{e.preventDefault();setDrag(false);void send(Array.from(e.dataTransfer.files))}}
        onClick={()=>picker.current?.click()}><FileUp/><strong>拖入文件</strong><span>或点击选择文件</span></button>
      <input hidden ref={picker} type="file" multiple onChange={e=>{void send(Array.from(e.target.files || []));e.target.value=""}}/>
    </div>
    <h2><Layers/>传输队列</h2><p>收到的文件存放在系统下载目录的 EdgeHop 文件夹。</p>
    {error && <p className="notice" role="alert">{error}</p>}
    {!view.items.length && !pending.length && <p className="empty">暂无文件传输</p>}
    {view.items.map(r=><div className="transfer-row" key={String(r.incoming)+r.id}>
      {r.incoming?<ArrowDownToLine/>:<ArrowUpFromLine/>}
      <div><strong>{r.name}</strong><small>{r.incoming?"接收":"发送"} · {bytes(r.done)} / {bytes(r.total)} · {r.state}</small>
      {r.state==="传输中" && <progress value={r.done} max={r.total || 1}/>}</div>
      {r.incoming && r.can_reveal && <button onClick={async()=>{setError("");try{await invoke("reveal_file",{id:r.id})}catch(e){setError(String(e))}}}>打开保存位置</button>}
      {!r.incoming && r.state==="传输中" && <button title="取消发送" onClick={()=>void invoke("file_abort",{id:r.id}).catch(e=>setError(String(e)))}><X size={16}/></button>}
    </div>)}
    {pending.map((name,i)=><p key={i}>{name} · 等待发送</p>)}
  </section>
}
