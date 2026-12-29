// Test-only driver. Build against the owner's unmodified ENet sources.
#include <enet/enet.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define CHECK(expr) do { if (!(expr)) { fprintf(stderr,"failed at line %d: %s\n",__LINE__,#expr); exit(1); } } while (0)

static unsigned char hello[] = {1,0,0,0,0};
static unsigned char login[256];
static size_t login_size;
static void pipe_event(const unsigned char *bytes, size_t size) {
    CHECK(size < 256);
    CHECK(putchar((int)size)!=EOF && fwrite(bytes,1,size,stdout)==size);
    CHECK(fflush(stdout)==0 && getchar()==1);
}
static unsigned char movement[61] = {4};
static unsigned char map[8252] = {4};
static void send_one(ENetPeer *peer, unsigned char *data, size_t n) {
    ENetPacket *p = enet_packet_create(data,n,ENET_PACKET_FLAG_RELIABLE);
    CHECK(p && enet_peer_send(peer,0,p)==0);
}
static void verify(ENetEvent *e, unsigned char *data, size_t n, int round, int index) {
    CHECK(e->channelID==0 && e->packet->dataLength==n);
    CHECK(memcmp(e->packet->data,data,n)==0);
    if (index==1 || index==4) {
        pipe_event(e->packet->data,n);
        enet_packet_destroy(e->packet);
        return;
    }
    char name[32];
    snprintf(name,sizeof name,"%d-%d.bin",round,index);
    FILE *f=fopen(name,"wb");
    CHECK(f && fwrite(e->packet->data,1,n,f)==n && fclose(f)==0);
    enet_packet_destroy(e->packet);
}
// Lose the first server data datagram after login. Subsequent fragments
// must wait for retransmission, and the following movement must stay ordered.
static unsigned faults;
static int ENET_CALLBACK lose_one(ENetHost *host, ENetEvent *event) {
    (void)event;
    // No other message in this session can produce a large datagram.
    if (host->receivedDataLength < 1000) return 0;
    host->intercept=NULL;
    faults++;
    return 1;
}
static void session(ENetHost *server,int round) {
    int size=getchar();
    CHECK(size>0 && size<256);
    login_size=(size_t)size;
    CHECK(fread(login,1,login_size,stdin)==login_size);
    ENetAddress local=server->address;
    local.port=0;
    ENetHost *client=enet_host_create(&local,1,1,0,0);
    CHECK(client);
    client->usingNewPacket=1;
    client->checksum=enet_crc32;
    CHECK(enet_host_compress_with_range_coder(client)==0);
    CHECK(enet_host_connect(client,&server->address,1,0));
    unsigned connected=0, closed=0, step=0;
    ENetHost *hosts[]={server,client};
    enet_uint32 start=enet_time_get();
    while (closed!=3 && enet_time_get()-start<5000) {
        for (unsigned i=0;i<2;i++) {
            ENetEvent e;
            int rc=enet_host_service(hosts[i],&e,1);
            CHECK(rc>=0);
            if (!rc) continue;
            if (e.type==ENET_EVENT_TYPE_CONNECT) {
                connected |= 1u<<i;
                if (!i) send_one(e.peer,hello,sizeof hello);
            } else if (e.type==ENET_EVENT_TYPE_DISCONNECT) {
                closed |= 1u<<i;
            } else {
                CHECK(e.type==ENET_EVENT_TYPE_RECEIVE && connected==3);
                switch(step++) {
                case 0:
                    CHECK(i==1);
                    verify(&e,hello,sizeof hello,round,0);
                    send_one(e.peer,login,login_size);
                    break;
                case 1:
                    CHECK(i==0);
                    verify(&e,login,login_size,round,1);
                    if (round==1) client->intercept=lose_one;
                    send_one(e.peer,map,sizeof map);
                    send_one(e.peer,movement,sizeof movement);
                    break;
                case 2:
                    CHECK(i==1);
                    verify(&e,map,sizeof map,round,2);
                    break;
                case 3:
                    CHECK(i==1);
                    verify(&e,movement,sizeof movement,round,3);
                    send_one(e.peer,movement,sizeof movement);
                    break;
                case 4:
                    CHECK(i==0);
                    verify(&e,movement,sizeof movement,round,4);
                    enet_peer_disconnect(e.peer,0);
                    break;
                default: CHECK(0);
                }
            }
        }
    }
    CHECK(step==5 && closed==3);
    enet_host_destroy(client);
}
int main(void) {
    CHECK(enet_initialize()==0);
    ENetAddress address={0};
    CHECK(enet_address_set_host(&address,"127.0.0.1")==0);
    ENetHost *server=enet_host_create(&address,1,1,0,0);
    CHECK(server && server->address.port);
    server->usingNewPacketForServer=1;
    server->checksum=enet_crc32;
    CHECK(enet_host_compress_with_range_coder(server)==0);
    // Non-compressible deterministic fixture forces multiple MTU-sized packets.
    unsigned state=42;
    for(size_t i=62;i<sizeof map;i++) {
        state=state*1664525u+1013904223u;
        map[i]=(unsigned char)(state>>24);
    }
    map[4]=4; map[16]=8; map[57]=32; map[60]=21;
    movement[30]=16; movement[31]=67; movement[34]=32; movement[35]=67;
    session(server,0);
    session(server,1);
    CHECK(faults==1);
    enet_host_destroy(server);
    enet_deinitialize();
    return 0;
}
