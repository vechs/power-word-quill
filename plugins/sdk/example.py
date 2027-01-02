"""Run from plugins/sdk. This loopback server is for development only."""
from wsgiref.simple_server import make_server, WSGIRequestHandler

from pwq_plugin import service


def count_publication(db, data):
    # Store an aggregate count only. One session may generate multiple publications.
    db.execute("CREATE TABLE IF NOT EXISTS counters(name TEXT PRIMARY KEY, n INTEGER NOT NULL)")
    db.execute("INSERT INTO counters VALUES ('published', 1) ON CONFLICT(name) DO UPDATE SET n=n+1")


class Quiet(WSGIRequestHandler):
    def log_message(self, *args):
        pass


if __name__ == "__main__":
    app = service("plugin.token", "events.sqlite", str.strip,
                  {"session.published.v1": count_publication})
    with make_server("127.0.0.1", 8871, app, handler_class=Quiet) as server:
        server.serve_forever()
