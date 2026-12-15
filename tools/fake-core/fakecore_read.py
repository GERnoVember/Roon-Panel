import socket, struct, sys
def fi(v):
    v &= 0xffffffff
    g=[]
    while True:
        g.append(v & 0x7f); v >>= 7
        if not v: break
    g.reverse(); return bytes([(x|0x80) if i<len(g)-1 else x for i,x in enumerate(g)])
fl=fi  # klein genug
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
def readfi(b,p):
    n=0
    while True:
        x=b[p]; p+=1; n=(n<<7)|(x&0x7f)
        if not x&0x80: return n,p
EXPECT_ID=bytes.fromhex(sys.argv[1])
srv=socket.socket(); srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR,1); srv.bind(('127.0.0.1',9332)); srv.listen(1)
c,_=srv.accept()
hello=c.recv(38); assert hello[:6]==b'ROON\x01\x04', hello
if hello[6:22]!=EXPECT_ID: c.send(b'ROON\x01\x81'); c.close(); sys.exit('falsche id '+hello[6:22].hex())
c.send(b'ROON\x01\x80'); assert c.recv(6)==b'ROON\x01\x02'; c.send(b'ROON\x01\x82'+bytes(16))
cr=c.recv(4096); assert cr[0]==0x47, cr[:4]
# ConnectResponse-ähnlich: ein Ping mit rid
c.send(req(1,b'',rid=99))
buf=b''
def frames():
    global buf
    while True:
        d=c.recv(65536)
        if not d: return
        buf+=d
        while len(buf)>=2:
            h=buf[0]; p=1; rid=None
            if h&0x40: rid,p=readfi(buf,p)
            ln,p=readfi(buf,p)
            if len(buf)<p+ln: break
            body=buf[p:p+ln]; buf=buf[p+ln:]
            yield h, rid, body
methods={}
for h,rid,body in frames():
    if h & 0x80: continue  # Antworten (z.B. Ping-Ack)
    cmd=h&0x3f
    if cmd==2:
        assert body==bytes.fromhex('bcd36e8478a3e111b2725b4a6188709b')
        c.send(resp(rid, st('Success')+fl(1)))
        # Typen + Objekte
        c.send(req(7, fi(10)+st('Sooloos.Broker.Api.Library')+fi(0)))
        c.send(req(7, fi(11)+st('Sooloos.Broker.Api.Profile')+fi(1)+st('string Sooloos.Broker.Api.Profile::Name')+fi(20), rid=5))
        c.send(req(7, fi(12)+st('Sooloos.Broker.Api.TagLite')+fi(2)+st('string Sooloos.Broker.Api.TagLite::Name')+fi(20)+st('int Sooloos.Broker.Api.TagLite::ItemCount')+fi(0)))
        c.send(req(7, fi(13)+st('Sooloos.Broker.Api.DataList<Sooloos.Broker.Api.TagLite>')+fi(0)))
        c.send(req(3, fl(40)+fi(10)+fi(0)))
        c.send(req(3, fl(41)+fi(11)+fi(1)+st('Stefan')+fi(0)))
    elif cmd==6:
        mid,p=readfi(body,0); ln,p=readfi(body,p); methods[mid]=body[p:p+ln].decode(); print('DEFMETHOD',mid,methods[mid])
    elif cmd==3:
        oid,p=readfi(body,0); mid,p=readfi(body,p); arg,p=readfi(body,p)
        print('CALL oid',oid,'method',methods[mid],'arg',arg)
        assert oid==40 and arg==41 and 'GetAllTagLites' in methods[mid]
        c.send(resp(rid, st('Success')+fl(700)))
        tags=[('★ 4,5',12),('★ 5',3),('Abend',40)]
        for i,(n,cnt) in enumerate(tags):
            c.send(req(3, fl(800+i)+fi(12)+fi(1)+st(n)+fi(2)+fi(cnt)+fi(0)))
        c.send(req(3, fl(700)+fi(13)+fi(len(tags))+b''.join(fl(800+i) for i in range(len(tags)))))
print('fertig')
