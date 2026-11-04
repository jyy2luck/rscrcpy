// 仅用于真实 Vue 界面的浏览器 QA；不打包进产品，不执行 ADB 或终端命令。
(async () => {
  const devices = [
    {serial:'QA-PIXEL-8',model:'Pixel 8 Pro',remark:'测试工作机',connection:'usb',status:'device'},
    {serial:'192.168.1.18:39811',model:'Xiaomi 14',remark:'',connection:'wireless',status:'device'},
    {serial:'QA-GALAXY',model:'Galaxy S23',remark:'',connection:'usb',status:'unauthorized'},
    {serial:'192.168.1.24:5555',model:'OnePlus 11',remark:'',connection:'wireless',status:'offline'}
  ];
  const settings = {adbPath:'',scrcpyPath:'',saveDir:'/QA/Recordings',maxSize:1920,maxFps:60,bitrateMbps:8,audio:true,stayAwake:false,showTouches:false,autoConnect:false,autoMirror:false,floatControl:false,concurrency:5,scrcpyOptions:{},extraArgs:[],environment:{}};
  const runtime = {settings,config:{profiles:{},appProfiles:{},controlOrder:[],favorites:{},recentPaths:{}},version:'0.1.0',configPath:'/QA/rscrcpy.json'};
  const sessions = [], recordings = [], calls = [], listeners = {};
  let id = 0;
  window.isTauri = true;
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    metadata:{currentWindow:{label:'main'},currentWebview:{label:'main'}},
    transformCallback: fn => { listeners[++id] = fn; return id; }, unregisterCallback: key => delete listeners[key],
    invoke: async (command,args={}) => {
      calls.push({command,args});
      switch(command) {
        case 'bootstrap': return structuredClone(runtime);
        case 'list_devices': return structuredClone(devices);
        case 'list_sessions': return structuredClone(sessions);
        case 'list_recordings': return structuredClone(recordings);
        case 'plugin:event|listen': return ++id;
        case 'plugin:event|emit': case 'plugin:event|emit_to': case 'plugin:event|unlisten': return;
        case 'get_settings': {
          const device = runtime.config.profiles[args.serial] || {};
          const app = runtime.config.appProfiles[args.serial+'/'+args.app] || {};
          return structuredClone({...runtime.settings,...device,...app,scrcpyOptions:{...runtime.settings.scrcpyOptions,...device.scrcpyOptions,...app.scrcpyOptions}});
        }
        case 'save_profile': {
          if(args.app) runtime.config.appProfiles[args.serial+'/'+args.app]=args.profile;
          else runtime.config.profiles[args.serial]=args.profile;
          return structuredClone(runtime);
        }
        case 'save_settings': runtime.settings=args.settings; return structuredClone(runtime);
        case 'start_mirror': sessions.push({id:'mirror-'+args.serial,serial:args.serial,pid:++id,status:'running',logs:[]});return;
        case 'stop_mirror': { const n=sessions.findIndex(s=>s.id===args.serial);if(n>=0)sessions.splice(n,1);return; }
        case 'start_recording': {const recording={id:'rec-'+(++id),serial:args.request.serial,status:'recording',path:'/QA/Recordings/screen.mp4',logs:[]};recordings.push(recording);return structuredClone(recording);}
        case 'stop_recording': recordings.find(r=>r.id===args.id).status='stopping';return;
        case 'device_details':return {manufacturer:'QA fixture',androidVersion:'15',battery:72,physicalSerial:args.serial};
        case 'preview_device':return [...Uint8Array.from(atob('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScLbtAAAAABJRU5ErkJggg=='),c=>c.charCodeAt(0))];
        case 'list_apps': return [{label:'设置',package:'com.android.settings',user:0,activity:'.Settings'},{label:'相机',package:'com.android.camera',user:0,activity:'.Camera'}];
        case 'list_files':return [{name:'Download',path:'/sdcard/Download',kind:'directory',size:0,modified:1793750400},{name:'notes.txt',path:'/sdcard/notes.txt',kind:'file',size:1024,modified:1793750400}];
        case 'save_paths':return;
        case 'open_terminal':setTimeout(()=>args.output.onmessage({type:'data',bytes:[...new TextEncoder().encode('UI integration fixture — no commands executed\r\n$ ')]}),50);return 'term-'+(++id);
        case 'close_terminal':case 'resize_terminal':case 'write_terminal':return;
        case 'discover_services':return [];
        case 'connect_device':return;
        case 'pair_device':return;
        case 'file_action':return;
        case 'screenshot':return '/QA/screen.png';
        case 'open_recording':case 'open_control':case 'control_device':return;
        default: throw new Error('Unexpected QA command '+command);
      }
    }
  };
  const state = await import('/src/lib/workspace.js');
  window.__uiQA = {devices, sessions, recordings, calls, state};
  await state.reload(); await state.refresh();
  return {devices:state.workspace.devices.length,ready:state.workspace.ready};
})()
