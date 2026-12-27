import sys,urllib.request,urllib.parse
def q(s,acc='text/tab-separated-values',t=55):
    r=urllib.request.Request('https://qlever.dev/api/wikidata',data=urllib.parse.urlencode({'query':s}).encode(),headers={'User-Agent':'jafari-maps/1.0','Accept':acc})
    return urllib.request.urlopen(r,timeout=t).read().decode()
if __name__=='__main__': print(q(sys.stdin.read())[:3000])
