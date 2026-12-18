# History belongs to the interactive Bash process. A child cannot clear it.
function varanda {
    if [[ ( ${1-} == reader || ${1-} == snippets ) && ${2-} == launch ]]; then
        local launch_status=0
        command varanda "$@" || launch_status=$?
        command varanda reader finish
        return "$launch_status"
    fi
    if [[ ${1-} != clear ]]; then
        command varanda "$@"
        return
    fi
    if (( $# != 1 )); then
        printf 'Usage: varanda clear\n' >&2
        return 2
    fi
    if [[ $- != *i* || ! -t 0 || ! ${TMUX_PANE-} =~ ^%[0-9]+$ ]]; then
        printf 'Run varanda clear at a Varanda Bash prompt.\n' >&2
        return 1
    fi
    local pane_id pane_pid label expected answer
    local record
    record=$(command tmux -L varanda display-message -p -t "$TMUX_PANE" '#{@uid} #{pane_pid} #{@label}') || return 1
    IFS=' ' read -r pane_id pane_pid label <<< "$record"
    expected="$HOME/.config/varanda/history/$pane_id.history"
    if [[ ! $pane_id =~ ^[a-zA-Z0-9_-]+$ || $pane_pid != "$BASHPID" ||
          ${HISTFILE-} != "$expected" || ! -f $expected || -L $expected ||
          ! -O $expected || ! -w $expected || $(command stat -c %h -- "$expected") != 1 ]]; then
        printf 'Cannot verify this terminal’s private Bash history. Nothing cleared.\n' >&2
        return 1
    fi
    IFS= read -r -p "Delete command history for $label? [y/N] " answer || return 1
    case $answer in
        y|Y|yes|YES) ;;
        *) printf 'Cancelled.\n'; return 0 ;;
    esac
    builtin history -c && builtin history -w "$expected" || {
        printf 'Could not finish clearing Bash history.\n' >&2
        return 1
    }
    printf 'Command history cleared for %s.\n' "$label"
}
