"""Run ram-demo.bin in an ARM emulator (needs unicorn): emulate_demo.py program.bin seconds"""
import struct,sys
from unicorn import *
from unicorn.arm_const import *
code=open(sys.argv[1],"rb").read()
mu=Uc(UC_ARCH_ARM,UC_MODE_ARM); mu.ctl_set_cpu_model(UC_CPU_ARM_926)
mu.mem_map(0x800000,0x28000); mu.mem_map(0x400000,0x1000); mu.mem_map(0,0x1000)
mu.mem_write(0x80C000,code)
regs={0x400074:0xffffffff,0x400108:0xffffffff,0x40007c:0xffffffff,0x400084:0xffffffff,0x400080:0,0x400088:0,0x400018:0}
CLK=[6,49,38]; DAT=[50,48,1]; t=[0]; other=set()
class C: pass
chips=[]
for i in range(3):
    c=C(); c.clk=c.dat=1; c.sh=[]; c.msg=[]; c.mem=[0]*16; c.ctl=0; chips.append(c)
frames=[]; frames_n=[0]
def pin(p): return regs[0x400080 if p<32 else 0x400088]>>(p%32)&1
def upd():
    for i,c in enumerate(chips):
        k,d=pin(CLK[i]),pin(DAT[i])
        if k and c.clk and d!=c.dat:
            m=c.msg; c.msg=[]; c.sh=[]
            if d and m:
                if m[0]==0xc0: assert len(m)==17,len(m); c.mem=m[1:]
                elif m[0]!=0x40:
                    c.ctl=m[0]
                    if i==2:
                        frames_n[0]+=1
                        s=tuple(tuple(x.mem) for x in chips)
                        if not frames or frames[-1][1]!=s: frames.append((t[0],s,[x.ctl for x in chips]))
        elif k and not c.clk:
            c.sh.append(d)
            if len(c.sh)==8: c.msg.append(sum(b<<n for n,b in enumerate(c.sh))); c.sh=[]
        c.clk,c.dat=k,d
def rd(u,a,ad,sz,v,_):
    if ad not in regs: other.add(hex(ad))
    val=regs.get(ad,0)
    if ad==0x400018 and val&(3<<26): t[0]+=(val&0x3ffffff)/26; val|=1<<29
    u.mem_write(ad,struct.pack("<I",val))
def wr(u,a,ad,sz,v,_):
    v&=0xffffffff
    if ad not in regs: other.add(hex(ad))
    regs[ad]=v
    if ad in(0x400080,0x400088): upd()
mu.hook_add(UC_HOOK_MEM_READ,rd,begin=0x400000,end=0x400fff); mu.hook_add(UC_HOOK_MEM_WRITE,wr,begin=0x400000,end=0x400fff)
lo=[0x826f00]
mu.reg_write(UC_ARM_REG_SP,0x826c00); mu.reg_write(UC_ARM_REG_LR,0x100)
import time; T=time.time()
mu.emu_start(0x80C000,0x100,timeout=int(float(sys.argv[2])*1e6))
def show(s):
    for y in range(10):
        r=""
        for x in range(10):
            i=10*y+9-x; b=[s[i//40][i%40//8*3+k]>>(i%8)&1 for k in range(3)]; r+=".RGYBMCW"[b[0]+2*b[1]+4*b[2]]
        print("   ",r)
print("returned",mu.reg_read(UC_ARM_REG_PC)==0x100,"device time %.1f s"%(t[0]/1e6),"frames",frames_n[0],"distinct",len(frames),"lowest write",hex(lo[0]),"other regs",other,"ctl",[hex(c.ctl) for c in chips],"mux",hex(regs[0x400074]),hex(regs[0x400108]),"dir",hex(regs[0x40007c]),hex(regs[0x400084]))
for f in frames[:5]: print("%.2f s"%(f[0]/1e6),[hex(c) for c in f[2]]); show(f[1])
