import base64
import json
import urllib.request


def _jsonrpc(args, data):
    url = 'http://localhost:{}/jsonrpc'.format(args.port)
    headers = {'Content-Type': 'application/json'}
    if args.username is not None:
        token = base64.b64encode(
            '{}:{}'.format(args.username, args.password).encode()).decode('ascii')
        headers['Authorization'] = 'Basic {}'.format(token)

    request = urllib.request.Request(
        url,
        method='POST',
        data=json.dumps(data).encode(),
        headers=headers)

    response = urllib.request.urlopen(request)

    print(response.read())


def _display(args):
    data = {
        'jsonrpc': '2.0',
        'method': 'Addons.ExecuteAddon',
        'params': {
            'addonid': 'script.cec-control',
            'params': {'command': args.action}
        },
        'id': 1
    }
    _jsonrpc(args, data)


def _av_receiver(args):
    if args.action == 'status':
        url = 'http://localhost:{}/avreceiver/status'.format(args.port)
    else:
        url = 'http://localhost:{port}/avreceiver/{action}?{param}={value}'
        if args.action in ['mute', 'unmute']:
            url = url.format(port=args.port, action='volume', param='mute',
                             value='true' if args.action == 'mute' else 'false')
        else:
            url = url.format(port=args.port, action='power',
                             param='power', value=args.action)

    request = urllib.request.Request(url, method='GET')

    response = urllib.request.urlopen(request)

    print(response.read())


def _kodi(args):
    data = {
        'jsonrpc': '2.0',
        'id': 1
    }
    if args.action in ['mute', 'unmute']:
        data.update(method='Application.SetMute', params={
            'mute': args.action == 'mute'})
    elif args.action in ['volume-decr', 'volume-incr']:
        data.update(method='Application.SetVolume', params={
            'volume': 'increment' if args.action == 'volume-incr' else 'decrement'})
    elif args.action == 'introspect':
        data.update(method='JSONRPC.Introspect')
    else:
        data.update(method='Application.Quit')

    _jsonrpc(args, data)


def _add_jsonrpc_credentials(parser):
    parser.add_argument('-u', '--user', '--username', dest='username')
    parser.add_argument('-P', '--password')


if __name__ == '__main__':
    import argparse

    parser = argparse.ArgumentParser(
        'Kodi proxy tester', usage='Methods made to help interact with the kodi proxy')
    parser.add_argument('-p', '--port', type=int, default=8079,
                        help='Port where kodi proxy listens')

    subparsers = parser.add_subparsers(
        dest='cmd', help='part of the kodiproxy to interact with')
    subparsers.required = True

    subparser = subparsers.add_parser('av', help='method for the avreceiver')
    subparser.add_argument('action', choices=['status', 'mute', 'unmute', 'on', 'off'])
    subparser.set_defaults(func=_av_receiver)

    subparser = subparsers.add_parser('display', help='switch the display through Kodi')
    subparser.add_argument('action', choices=['on', 'off'])
    _add_jsonrpc_credentials(subparser)
    subparser.set_defaults(func=_display)

    subparser = subparsers.add_parser('kodi', help='method for Kodi JSON-RPC')
    subparser.add_argument(
        'action', choices=['mute', 'unmute', 'volume-decr', 'volume-incr', 'off', 'introspect'])
    _add_jsonrpc_credentials(subparser)
    subparser.set_defaults(func=_kodi)

    args = parser.parse_args()
    if 'username' in args:
        if (args.username is None) != (args.password is None):
            parser.error('Both --user and --password must be provided together')
    args.func(args)
