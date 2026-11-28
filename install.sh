#!/bin/bash

FILE_REPOSITORY_PATH=/file_repository

LIB_PATH="/usr/lib/kp-rust"
CUR_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
BINARY_PATH=${1:-"$CUR_DIR/kodiproxy"}
SYSTEMD_SERVICE=kodiproxy.service

# Ensure the user kp that is used to run the proxy exists
function create_user() {
    id -u kp > /dev/null 2>&1
    if [[ $? -ne 0 ]]; then
        echo "Creating kp user"
        sudo useradd -M kp
	# video group is needed to use CEC
	sudo usermod -a -G video kp
    else
        echo "User kp already exists. Not recreating it"
    fi
}

# Copies the provided binary and settings where they're needed
function install_lib() {
    local binary=$1
    local to=$2
    echo "Copying files"
    sudo mkdir -p $to
    sudo install -m 755 "$binary" "$to/kodiproxy"
    copy_settings_file "$to/kodiproxy.json" <<'EOF'
{
    "cec": {
        "cecVersion": "4.0.4"
    },
    "file": {
        "rootPath": "%FILE_REPOSITORY_PATH%"
    },
    "jrpc": {
        "target": "%JRPC_TARGET%"
    },
    "logging": {
        "enabled": true,
        "level": "WARN"
    },
    "receiver": {
        "desiredInput": "AUXB",
        "target": "http://%RECEIVER_IP%"
    },
    "server": {
        "host": "[::]:%PORT%"
    },
    "vtuner": {
        "cachePath": "/var/cache/kp/vtuner",
        "stationsFile": null
    }
}
EOF
    sudo chown -R kp:kp $to
}

# Gather some information from the user
function get_settings() {
    local lastInstall=$CUR_DIR/install.last
    local user_input
    if [[ -e $lastInstall ]]; then
        source $lastInstall
    fi

    PORT=${PORT:-"8079"}
    echo "Please give the port on which the server will be launched (default: $PORT):"
    read user_input
    PORT=${user_input:-"$PORT"}
    if [[ -z $PORT ]]; then
        echo "Error: no port provided"
        \exit 1
    fi

    echo -ne "Please give the IP of the receiver "
    if [[ -n $RECEIVER_IP ]]; then
        echo "(default: $RECEIVER_IP):"
    else
        echo "(eg: 192.168.2.40):"
    fi
    read user_input
    RECEIVER_IP=${user_input:-"$RECEIVER_IP"}
    if [[ -z $RECEIVER_IP ]]; then
        echo "Error: no receiver ip given"
        \exit 1
    fi

    echo -ne "Please give the url of the jsonrpc server "
    if [[ -n $JRPC_TARGET ]]; then
        echo "(default: $JRPC_TARGET):"
    else
        echo "(eg: http://localhost:8081/jsonrpc):"
    fi
    read user_input
    JRPC_TARGET=${user_input:-"$JRPC_TARGET"}
    if [[ -z $JRPC_TARGET ]]; then
        echo "Error: no jsonrpc target given"
        \exit 1
    fi

    printf "PORT=$PORT\nRECEIVER_IP=$RECEIVER_IP\nJRPC_TARGET=$JRPC_TARGET\n" > $lastInstall
}

# Renders a template from stdin with the configured settings
function copy_settings_file() {
    local destination=$1
    sed "s;%FILE_REPOSITORY_PATH%;$FILE_REPOSITORY_PATH;g" | \
            sed "s;%JRPC_TARGET%;$JRPC_TARGET;g" | \
            sed "s;%RECEIVER_IP%;$RECEIVER_IP;g" | \
            sed "s;%PORT%;$PORT;g" | \
            sudo tee "$destination" > /dev/null
}

# Stops the previously installed kodiproxy service
function stop_systemd_service() {
    echo 'Stopping systemd service'
    local enabled=$(systemctl is-enabled $SYSTEMD_SERVICE)
    local active='notactive'
    if [[ $enabled == 'enabled' ]]; then
        active=$(systemctl is-active $SYSTEMD_SERVICE)
    fi
    if [[ $active == 'active' ]]; then
        sudo systemctl stop $SYSTEMD_SERVICE
    fi
    if [[ $enabled == 'enabled' ]]; then
        sudo systemctl disable $SYSTEMD_SERVICE
    fi
}

# Creates and starts the service so it's run in the background and started automatically
function install_systemd_service() {
    echo 'Installing systemd service'
    copy_settings_file "/lib/systemd/system/kodiproxy.service" <<'EOF'
# systemd daemon to run kodi proxy
[Unit]
Description=Kodiproxy service

[Service]
User=kp
ExecStart=/usr/lib/kp-rust/kodiproxy -c /usr/lib/kp-rust/kodiproxy.json
ExecStop=curl 'http://localhost:%PORT%/exit'
Restart=on-failure

[Install]
WantedBy=multi-user.target
EOF

    sudo systemctl enable $SYSTEMD_SERVICE
    sudo systemctl start $SYSTEMD_SERVICE
}

# Sets up the file repository folder
function setup_file_repo {
    sudo mkdir -p $FILE_REPOSITORY_PATH
    sudo chown -R kp:kp $FILE_REPOSITORY_PATH
}

# Sets up writable storage for vTuner station icons
function setup_vtuner_cache {
    sudo mkdir -p /var/cache/kp/vtuner/icons
    sudo chown -R kp:kp /var/cache/kp/vtuner
}

# Do all the stuff
if [[ ! -f $BINARY_PATH ]]; then
    echo "Error: kodiproxy binary not found: $BINARY_PATH" >&2
    echo "Place kodiproxy beside this script or pass its path as the first argument." >&2
    exit 1
fi

create_user
setup_file_repo
setup_vtuner_cache
get_settings
stop_systemd_service
install_lib "$BINARY_PATH" "$LIB_PATH"
install_systemd_service
