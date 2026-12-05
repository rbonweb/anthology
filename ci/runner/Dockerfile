FROM ghcr.io/actions/actions-runner:2.338.2@sha256:6d0b2d80d80f143f77dcb676e50920100bbb547e39e883454d57f45ab8c31300
# The official runner image (Ubuntu 24.04; git, curl, jq, the Docker CLI) plus node and npm, which
# shims-distros uses on the host side and the job-started hook uses to read the event file. Nothing
# else is installed on the machine.
USER root
RUN apt-get update -qq \
    && apt-get install -y -qq --no-install-recommends nodejs npm \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir /state \
    && chown runner:runner /state
COPY entrypoint.sh /usr/local/bin/anthology-runner
# The runner takes a job hook only when its path ends in .sh, .ps1 or .js.
COPY job-started.sh /usr/local/bin/anthology-job-started.sh
COPY clean-workspace.sh /usr/local/bin/anthology-clean-workspace.sh
RUN chmod 755 /usr/local/bin/anthology-runner /usr/local/bin/anthology-job-started.sh \
    /usr/local/bin/anthology-clean-workspace.sh
USER runner
ENTRYPOINT ["/usr/local/bin/anthology-runner"]
