"""Pinned public HTTPS transport for separately authorized broker requests.
No browser profile, proxy, authentication, automatic redirects, arbitrary headers
or direct model control. IPv4-only pilot.
A connection uses a checked numeric DNS address and validates the original host
with the system TLS trust store. Run under a separate hard process deadline.
This is not kernel-level browser network confinement.
"""
import argparse
import http.client
import ipaddress
import json
import queue
import re
import socket
import ssl
import threading
import time
from urllib.parse import urlsplit

MAX_BODY=65536
MAX_RESEARCH_DOCUMENT=1024*1024
HOST_RE=re.compile(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?")

def scope(url, origin):
    for value in (url,origin):
        if not isinstance(value,str) or not 1<=len(value)<=2048 or any(not 33<=ord(c)<=126 for c in value) or "\\" in value:
            raise ValueError("invalid HTTPS URL")
    o=urlsplit(origin);u=urlsplit(url)
    host=o.hostname or ""
    if o.scheme!="https" or o.netloc!=host or o.path or o.query or o.fragment or o.username is not None:
        raise ValueError("origin must be canonical https://public-host")
    labels=host.split(".")
    if not 2<=len(labels) or len(host)>253 or not all(HOST_RE.fullmatch(x) for x in labels) or not labels[-1].isalpha():
        raise ValueError("DNS hostname required")
    if host=="localhost" or host.endswith((".localhost",".local",".internal",".home.arpa",".test",".invalid",".onion")):
        raise ValueError("non-public DNS suffix")
    if u.scheme!="https" or u.netloc!=host or u.fragment or not u.path.startswith("/") or u.path.startswith("//"):
        raise ValueError("exact origin and absolute path required")
    return host,u.path+("?" + u.query if u.query else "")

def public_ipv4(value):
    ip=ipaddress.IPv4Address(value)
    # is_global alone varies by Python release and includes multicast.
    if not ip.is_global or ip.is_multicast or ip.is_reserved or ip.is_loopback or ip.is_link_local or ip.is_unspecified or ip.is_private:
        raise ValueError("non-public IPv4 address denied")
    return str(ip)

def resolve(host):
    result=queue.Queue(maxsize=1)
    def query():
        try:result.put((True,socket.getaddrinfo(host,443,socket.AF_INET,socket.SOCK_STREAM,socket.IPPROTO_TCP)))
        except Exception as e:result.put((False,e))
    threading.Thread(target=query,daemon=True).start()
    ok,data=result.get(timeout=4)
    if not ok:raise data
    if not 1<=len(data)<=32:raise ValueError("DNS result budget")
    # Reject mixed public/private results rather than selecting around them.
    ips=sorted({public_ipv4(row[4][0]) for row in data})
    return ips[0]

def tls_context():
    # Windows chain building can retrieve missing intermediate certificates
    # from AIA. OpenSSL's static root snapshot cannot do that on a cold cache.
    import sys
    if sys.platform == "win32":
        try:
            import truststore
        except ImportError:
            pass
        else:
            return truststore.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    return ssl.create_default_context()

class PinnedHTTPS(http.client.HTTPSConnection):
    def __init__(self,host,ip):
        super().__init__(host,443,timeout=4,context=tls_context())
        self.ip=public_ipv4(ip)
    def connect(self):
        if self._tunnel_host:raise ValueError("proxy tunnel denied")
        raw=socket.socket(socket.AF_INET,socket.SOCK_STREAM,socket.IPPROTO_TCP)
        try:
            raw.settimeout(4)
            raw.connect((self.ip,443))
            if raw.getpeername()[0]!=self.ip:raise ValueError("connected peer mismatch")
            self.sock=self._context.wrap_socket(raw,server_hostname=self.host)
        except BaseException:
            raw.close()
            raise

def bounded_body(r, *, script=False, research_document=False):
    if r.status!=200:raise ValueError("non-200 or redirect denied")
    headers=r.getheaders()
    values=lambda name:[v for k,v in headers if k.lower()==name]
    transfer=values("transfer-encoding")
    encoding=values("content-encoding")
    if len(encoding)>1 or any(v.strip().lower()!="identity" for v in encoding):
        raise ValueError("unsupported content encoding")
    if transfer and (len(transfer)!=1 or transfer[0].strip().lower()!="chunked" or values("content-length") or not r.chunked):
        raise ValueError("ambiguous or unsupported transfer encoding")
    if len(values("content-type"))!=1:raise ValueError("missing or duplicate content type")
    media=values("content-type")[0].split(";",1)[0].strip().lower()
    if media not in (("text/javascript","application/javascript") if script else ("text/html","text/plain","application/json")):raise ValueError("unsupported media")
    lengths=values("content-length")
    if research_document:
        if script or media not in ("text/html","text/plain"):
            raise ValueError("research document must be HTML or plain text")
        if not transfer and (len(lengths)!=1 or not re.fullmatch(r"[0-9]{1,7}",lengths[0])
                             or int(lengths[0])>MAX_RESEARCH_DOCUMENT):
            raise ValueError("research document exceeds the download budget")
        deadline=time.monotonic()+6
        raw=bytearray()
        while len(raw)<=MAX_RESEARCH_DOCUMENT:
            if time.monotonic()>=deadline:
                raise TimeoutError("research document download deadline")
            chunk=r.read1(min(16384,MAX_RESEARCH_DOCUMENT+1-len(raw)))
            if not chunk:
                break
            raw.extend(chunk)
        if len(raw)>MAX_RESEARCH_DOCUMENT:
            raise ValueError("research document exceeds the download budget")
        if not transfer and len(raw)!=int(lengths[0]):
            raise ValueError("incomplete research document")
        return media,raw
    if transfer:
        # Use the standard library's chunk decoder, not a new HTTP parser.
        # A single extra decoded byte detects oversize without reading all
        # chunks. The external smoke process retains its hard time limit.
        raw=r.read(MAX_BODY+1)
        if len(raw)>MAX_BODY:raise ValueError("decoded response exceeds budget")
        return media,raw
    if len(lengths)!=1 or not re.fullmatch(r"[0-9]{1,6}",lengths[0]) or int(lengths[0])>MAX_BODY:
        raise ValueError("invalid or unbounded response length")
    raw=r.read(int(lengths[0]))
    if len(raw)!=int(lengths[0]):raise ValueError("incomplete response")
    return media,raw

def verify_redirect(source,destination):
    """Check one granted hop. Never send Chromium a Location header."""
    origin="https://"+urlsplit(source).netloc
    host,target=scope(source,origin)
    scope(destination,origin)
    if source==destination:
        raise ValueError("redirect loop")
    connection=PinnedHTTPS(host,resolve(host))
    try:
        connection.request("GET",target,headers={"Accept-Encoding":"identity","Connection":"close"})
        response=connection.getresponse()
        if response.status not in (301,302,303,307,308):
            raise ValueError("expected redirect")
        locations=[v for k,v in response.getheaders() if k.lower()=="location"]
        if len(locations)!=1:
            raise ValueError("ambiguous redirect")
        location=locations[0]
        if location.startswith("/") and not location.startswith("//"):
            location=origin+location
        if location!=destination:
            raise PermissionError("unexpected redirect destination")
        return response.status
    finally:
        connection.close()


def fetch(url,origin,approve,*,interactive=False,script=False,research_document=False):
    host,target=scope(url,origin)
    if approve({"method":"GET","origin":origin,"url":url}) is not True:raise PermissionError("HTTPS GET declined")
    ip=resolve(host)
    connection=PinnedHTTPS(host,ip)
    try:
        connection.request("GET",target,headers={"Accept-Encoding":"identity","Accept":"text/html, text/plain, application/json",
            "User-Agent":"OpenDive/1.0 (https://github.com/sampathkumar-co/OpenDive-CUA)"})
        response=connection.getresponse()
        media,raw=bounded_body(response,script=script,research_document=research_document)
        extra={}
        if interactive:
            security={}
            for key,value in response.getheaders():
                name=key.lower()
                if name in ("content-security-policy","x-frame-options","x-content-type-options",
                            "cross-origin-resource-policy","cross-origin-opener-policy",
                            "cross-origin-embedder-policy","permissions-policy","referrer-policy"):
                    if name in security or any(ord(c)<32 or ord(c)>126 for c in value):
                        raise ValueError("ambiguous security header")
                    security[name]=value
                if name=="content-disposition":
                    raise ValueError("download denied")
            extra["security_headers"]=security
        return {**extra,"url":url,"status":200,"media":media,"pinned_ipv4":ip,"bytes":len(raw),"body":raw.decode("utf-8",errors="strict"),"authorization":"observation_only","task_outcome_verified":False,"untrusted_content":True}
    finally:connection.close()

def post_fields(url, fields, form):
    """Single exact mutation. Never follow redirects or retry a lost reply."""
    from urllib.parse import urlencode
    host,target=scope(url,"https://"+urlsplit(url).netloc)
    if (type(form) is not bool or not isinstance(fields,dict) or not 1<=len(fields)<=32
            or not all(isinstance(k,str) and k and isinstance(v,str) for k,v in fields.items())):
        raise ValueError("invalid public fields")
    body=(urlencode(fields) if form else json.dumps(fields,separators=(",",":"))).encode()
    if len(body)>8192:
        raise ValueError("oversized body")
    connection=PinnedHTTPS(host,resolve(host))
    try:
        connection.request("POST",target,body=body,headers={
            "Content-Type":"application/x-www-form-urlencoded" if form else "application/json",
            "Accept-Encoding":"identity","Connection":"close"})
        response=connection.getresponse()
        if response.status not in (200,201,204):
            raise RuntimeError("unexpected write response, outcome uncertain")
        return response.status
    finally:
        connection.close()


if __name__=="__main__":
    import unittest
    from unittest.mock import patch
    class Tests(unittest.TestCase):
        def test_scope(self):
            self.assertEqual(scope("https://example.com/a?x=1","https://example.com"),("example.com","/a?x=1"))
            for url,origin in [("http://example.com/","https://example.com"),("https://other.com/","https://example.com"),("https://example.com@other.com/","https://example.com"),("https://example.com:443/","https://example.com"),("https://example.com//other.com","https://example.com"),("https://example.com/#x","https://example.com"),("https://127.0.0.1/","https://127.0.0.1"),("https://a.local/","https://a.local"),("https://example.com/","https://example.com/")]:
                with self.subTest(url=url,origin=origin),self.assertRaises(ValueError):scope(url,origin)
        def test_addresses(self):
            self.assertEqual(public_ipv4("93.184.216.34"),"93.184.216.34")
            for ip in ("127.0.0.1","10.0.0.1","169.254.169.254","192.168.1.1","100.64.0.1","224.0.0.1","192.0.2.1","0.0.0.0","240.0.0.1"):
                with self.subTest(ip=ip),self.assertRaises(ValueError):public_ipv4(ip)
            records=[(socket.AF_INET,socket.SOCK_STREAM,6,"",("93.184.216.34",443)),(socket.AF_INET,socket.SOCK_STREAM,6,"",("127.0.0.1",443))]
            with patch("socket.getaddrinfo",return_value=records),self.assertRaises(ValueError):resolve("example.com")
        def test_denial_before_dns(self):
            with patch("socket.getaddrinfo") as dns,self.assertRaises(PermissionError):
                fetch("https://example.com/","https://example.com",lambda _:False)
            dns.assert_not_called()
        def test_response(self):
            class Response:
                def __init__(self,status,headers,body):self.status=status;self.headers=headers;self.body=body
                def getheaders(self):return self.headers
                def read(self,n):return self.body[:n]
            base=[("Content-Type","text/plain"),("Content-Length","3")]
            self.assertEqual(bounded_body(Response(200,base,b"abc")),("text/plain",b"abc"))
            for status,headers,body in [(302,base,b"abc"),(200,base+[("Content-Length","3")],b"abc"),(200,base+[("Transfer-Encoding","chunked")],b"abc"),(200,base,b"ab"),(200,[("Content-Type","text/plain"),("Content-Length","65537")],b"")]:
                with self.assertRaises(ValueError):bounded_body(Response(status,headers,body))
        def test_real_chunk_decoder(self):
            import io
            class Wire:
                def __init__(self,data):self.data=data
                def makefile(self,*_):return io.BytesIO(self.data)
            def response(chunks,extra=b""):
                wire=b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n"+extra+b"\r\n"+chunks
                r=http.client.HTTPResponse(Wire(wire));r.begin();return r
            self.assertEqual(bounded_body(response(b"3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n")),("text/plain",b"abcde"))
            for extra in (b"Content-Length: 5\r\n",b"Transfer-Encoding: chunked\r\n",b"Content-Encoding: gzip\r\n"):
                with self.subTest(extra=extra),self.assertRaises(ValueError):
                    bounded_body(response(b"5\r\nabcde\r\n0\r\n\r\n",extra))
            with self.assertRaises(http.client.IncompleteRead):bounded_body(response(b"5\r\nab"))
            with self.assertRaises(ValueError):bounded_body(response(b"10001\r\n"+b"x"*65537+b"\r\n0\r\n\r\n"))
    unittest.main()
