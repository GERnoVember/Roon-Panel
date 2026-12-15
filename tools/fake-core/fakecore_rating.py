# Fake-Core mit Tag-Listen pro Titel; bedient mehrere Verbindungen nacheinander.
import socket, sys
def fi(v):
    v &= 0xffffffff; g=[]
    while True:
        g.append(v & 0x7f); v >>= 7
        if not v: break
    g.reverse(); return bytes([(x|0x80) if i<len(g)-1 else x for i,x in enumerate(g)])
def fl(v):
    g=[]
    while True:
        g.append(v & 0x7f); v >>= 7
        if not v: break
    g.reverse(); return bytes([(x|0x80) if i<len(g)-1 else x for i,x in enumerate(g)])
def st(s): b=s.encode(); return fi(len(b))+b
def req(cmd, body, rid=None):
    if rid is None: return bytes([cmd])+fi(len(body))+body
    return bytes([cmd|0x40])+fi(rid)+fi(len(body))+body
def resp(rid, body): return bytes([0xc0])+fi(rid)+fi(len(body))+body
def rf(b,p):
    n=0
    while True:
        x=b[p]; p+=1; n=(n<<7)|(x&0x7f)
        if not x&0x80: return n,p
IN_LIB = sys.argv[1]=='lib'
ZONE=bytes.fromhex('1601aabbccdd')
state={'tags':{'Rating: 3':900,'Abend':901}, 'track_tags':{901}, 'next':950, 'listid':5000}
# Titel startet mit Tag "Abend" (kein Rating)
srv=socket.socket(); srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR,1); srv.bind(('127.0.0.1',9332)); srv.listen(5)
def serve(c):
    c.recv(38); c.send(b'ROON\x01\x80'); c.recv(6); c.send(b'ROON\x01\x82'+bytes(16)); c.recv(4096)
    c.send(req(1,b'',rid=99))
    ctypes={}; methods={}; buf=b''
    def frames():
        nonlocal buf
        while True:
            d=c.recv(65536)
            if not d: return
            buf+=d
            while len(buf)>=2:
                h=buf[0]; p=1; rid=None
                if h&0x40: rid,p=rf(buf,p)
                ln,p=rf(buf,p)
                if len(buf)<p+ln: break
                body=buf[p:p+ln]; buf=buf[p+ln:]
                yield h,rid,body
    def defs(tid,name,members):
        b=fi(tid)+st(name)+fi(len(members))
        for n,t in members: b+=st(n)+fi(t)
        c.send(req(7,b))
    def push(oid,tid,fields,cmd=3):
        b=fl(oid)+fi(tid)
        for i,v in fields: b+=fi(i)+v
        c.send(req(cmd,b+fi(0)))
    def push_tags():
        for n,o in state['tags'].items(): push(o,12,[(1,st(n))])
    def push_track_list(cmd=3):
        state['listid']+=1; lid=state['listid']
        items=sorted(state['track_tags'])
        c.send(req(3, fl(lid)+fi(13)+fi(len(items))+b''.join(fl(o) for o in items)))
        push(61,18,[(1,st('Wheelchair')),(2,fl(777)),(3,b'\x01'+fl(777)),(4,fl(lid)),(5,fl(451))],cmd=cmd)
    def decode_inline(b,p):
        m,p=rf(b,p); assert m==1
        tid,p=rf(b,p); ln,p=rf(b,p); sub=b[p:p+ln]; p+=ln
        name,members=ctypes[tid]; out={}; q=0
        while True:
            idx,q=rf(sub,q)
            if idx==0: break
            mname,pt=members[idx-1]; short=mname.split('::')[-1]
            if pt==23:
                mk,_q=rf(sub,q)
                if mk==1: v,q=decode_inline(sub,q)
                else: v=('ref',mk); q=_q
            elif pt==24:
                l,q=rf(sub,q); inner=sub[q:q+l]; q+=l; cnt,r=rf(inner,0); items=[]
                for _ in range(cnt): o,r=rf(inner,r); items.append(o)
                v=items
            elif pt==20: l,q=rf(sub,q); v=sub[q:q+l].decode(); q+=l
            elif pt==2: v=bool(sub[q]); q+=1
            else: raise Exception('pt %d'%pt)
            out[short]=v
        return (name.split('.')[-1],out),p
    for h,rid,body in frames():
        if h&0x80: continue
        cmd=h&0x3f
        if cmd==5:
            tid,p=rf(body,0); ln,p=rf(body,p); name=body[p:p+ln].decode(); p+=ln; n,p=rf(body,p); mem=[]
            for _ in range(n):
                l,p=rf(body,p); mn=body[p:p+l].decode(); p+=l; pt,p=rf(body,p); mem.append((mn,pt))
            ctypes[tid]=(name,mem)
        elif cmd==6:
            mid,p=rf(body,0); ln,p=rf(body,p); methods[mid]=body[p:p+ln].decode()
        elif cmd==2:
            c.send(resp(rid, st('Success')+fl(1)))
            defs(10,'Sooloos.Broker.Api.Library',[]); defs(11,'Sooloos.Broker.Api.Profile',[('string Sooloos.Broker.Api.Profile::Name',20)])
            defs(12,'Sooloos.Broker.Api.ExplicitTagLite',[('string Sooloos.Broker.Api.ExplicitTagLite::Name',20)])
            defs(13,'Sooloos.Broker.Api.DataList<Sooloos.Broker.Api.TagLite>',[])
            defs(14,'Sooloos.Broker.Api.Zone',[('System.Sooid Sooloos.Broker.Api.Zone::ZoneId',4),('Sooloos.Broker.Api.TransportItem Sooloos.Broker.Api.Zone::NowPlaying',23)])
            defs(15,'Sooloos.Broker.Api.TransportItem',[('x Sooloos.Broker.Api.TransportItem::Tracks',23)])
            defs(16,'Sooloos.Broker.Api.DataList<Sooloos.Broker.Api.TransportTrack>',[])
            defs(17,'Sooloos.Broker.Api.TransportTrack',[('bool Sooloos.Broker.Api.TransportTrack::IsCurrent',2),('x Sooloos.Broker.Api.TransportTrack::Track',23)])
            defs(18,'Sooloos.Broker.Api.TrackLite',[('string Sooloos.Broker.Api.TrackLite::Title',20),('long Sooloos.Broker.Api.TrackLite::TrackId',1),('long? Sooloos.Broker.Api.TrackLite::LibraryTrackId',11),('x Sooloos.Broker.Api.TrackLite::Tags',23),('int Sooloos.Broker.Api.TrackLite::LengthSeconds',0)])
            defs(19,'Sooloos.Broker.Api.CreateTagResult',[('x Sooloos.Broker.Api.CreateTagResult::NewTag',23)])
            push(40,10,[]); push(41,11,[(1,st('Test User'))])
            push(60,18,[(1,st('Wheelchair')),(2,fl(555)),(3,(b'\x01'+fl(777)) if IN_LIB else b'\x00'),(5,fl(451))])
            push_tags(); push_track_list()
            push(53,17,[(1,b'\x01'),(2,fl(60))])
            c.send(req(3, fl(51)+fi(16)+fi(1)+fl(53)))
            push(50,15,[(1,fl(51))])
            push(49,14,[(1,fi(len(ZONE))+ZONE),(2,fl(50))])
        elif cmd==3:
            oid,p=rf(body,0); mid,p=rf(body,p); sig=methods[mid]; name=sig.split('::')[1].split('(')[0]
            if name=='GetAllTagLites':
                push_tags(); items=list(state['tags'].values())
                c.send(resp(rid, st('Success')+fl(700)))
                c.send(req(3, fl(700)+fi(13)+fi(len(items))+b''.join(fl(o) for o in items)))
            elif name=='GetTrackLite':
                c.send(resp(rid, st('Success')+fl(61)))
            elif name=='CreateTag':
                v,_=decode_inline(body,p); n=v[1]['Name']; o=state['next']; state['next']+=1
                state['tags'][n]=o; push(o,12,[(1,st(n))]); print('CreateTag',n,o)
                push(800,19,[(1,fl(o))]); c.send(resp(rid, st('Success')+fl(800)))
            elif name=='EditTag':
                tag,p=rf(body,p); v,_=decode_inline(body,p); ex=v[1]['EditExplicitTag'][1]
                for t in ex.get('AddTracks',[]): assert t==61; state['track_tags'].add(tag)
                for t in ex.get('RemoveTracks',[]): assert t==61; state['track_tags'].discard(tag)
                print('EditTag',tag,ex)
                c.send(resp(rid, st('Success')+fl(0)))
                push_track_list(cmd=5)
            else: print('??',sig)
    c.close()
while True:
    try:
        c,_=srv.accept(); serve(c)
        names={o:n for n,o in state['tags'].items()}; print('  Titel-Tags jetzt:', sorted(names[o] for o in state['track_tags']))
    except Exception as e:
        print('FEHLER', repr(e)); break
